use crate::error::AppError;
use crate::fs::list::to_wide_z;
use crate::model::CancelToken;
use crate::search::mft::{
    apply_fixup, le_u16, le_u32, le_u64, parse_mft_record, DataRun, NtfsVolumeInfo,
    ParsedMftRecord, FRN_MASK,
};
use std::ffi::c_void;
use std::mem::{offset_of, size_of};
use windows::core::{Error as WinError, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_HANDLE_EOF, GENERIC_READ, HANDLE, WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, SetFilePointerEx, FILE_BEGIN, FILE_FLAG_SEQUENTIAL_SCAN,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Ioctl::{
    FSCTL_GET_NTFS_FILE_RECORD, FSCTL_GET_NTFS_VOLUME_DATA, NTFS_FILE_RECORD_INPUT_BUFFER,
    NTFS_FILE_RECORD_OUTPUT_BUFFER, NTFS_VOLUME_DATA_BUFFER,
};
use windows::Win32::System::IO::DeviceIoControl;

/// NTFS Update Sequence Array (USA) fixup stride in bytes (always 512, even on 4K-native disks).
pub const USA_STRIDE: usize = 512;
const MFT_READ_CHUNK: usize = 1024 * 1024;
const RECORD_HDR_OFFSET: usize = offset_of!(NTFS_FILE_RECORD_OUTPUT_BUFFER, FileRecordBuffer);

/// RAII wrapper around an open raw Win32 volume handle (`\\.\X:`).
pub struct VolumeHandle(pub(crate) HANDLE);

// SAFETY: Kernel volume handles are safe to transfer across threads when serialized by a mutex.
unsafe impl Send for VolumeHandle {}
// SAFETY: Kernel volume handles are accessed through synchronized helpers only.
unsafe impl Sync for VolumeHandle {}

impl Drop for VolumeHandle {
    fn drop(&mut self) {
        // SAFETY: `self.0` is an open Win32 handle obtained from `CreateFileW`.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Extracts the Win32 error code from a `windows::core::Error`.
pub fn win32_err_code(err: &WinError) -> u32 {
    WIN32_ERROR::from_error(err).map_or(err.code().0 as u32, |w| w.0)
}

/// Maps a Win32 error into `AppError` with operation context.
pub fn io_err(err: &WinError, ctx: &str) -> AppError {
    AppError::from_win32_code(win32_err_code(err), ctx)
}

/// Opens a raw NTFS volume handle (`\\.\X:`) for sequential read access.
pub fn open_volume_read(drive: char) -> Result<VolumeHandle, AppError> {
    if !drive.is_ascii_alphabetic() {
        return Err(AppError::InvalidPath(drive.to_string()));
    }
    let vol_path = format!(r"\\.\{}:", drive.to_ascii_uppercase());
    let wide = to_wide_z(&vol_path);
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    // SAFETY: `wide` is a NUL-terminated UTF-16 volume device path (`\\.\X:`).
    let h = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_READ.0,
            share,
            None,
            OPEN_EXISTING,
            FILE_FLAG_SEQUENTIAL_SCAN,
            None,
        )
    }
    .map_err(|e| io_err(&e, &vol_path))?;
    if h.is_invalid() {
        Err(AppError::InvalidPath(vol_path))
    } else {
        Ok(VolumeHandle(h))
    }
}

/// Queries NTFS volume geometry and `$MFT` start/length via `FSCTL_GET_NTFS_VOLUME_DATA`.
pub fn get_ntfs_volume_data(vol: &VolumeHandle) -> Result<NtfsVolumeInfo, AppError> {
    let (mut data, mut ret) = (NTFS_VOLUME_DATA_BUFFER::default(), 0u32);
    let out_ptr = (&raw mut data).cast::<c_void>();
    let out_len = size_of::<NTFS_VOLUME_DATA_BUFFER>() as u32;
    // SAFETY: `vol.0` is an open volume handle and `data` is valid writable output storage.
    unsafe {
        DeviceIoControl(
            vol.0,
            FSCTL_GET_NTFS_VOLUME_DATA,
            None,
            0,
            Some(out_ptr),
            out_len,
            Some(&raw mut ret),
            None,
        )
    }
    .map_err(|e| io_err(&e, "FSCTL_GET_NTFS_VOLUME_DATA"))?;
    if data.BytesPerSector < 512
        || data.BytesPerFileRecordSegment < 512
        || data.BytesPerCluster < data.BytesPerSector
    {
        return Err(AppError::Unsupported("NTFS volume geometry".into()));
    }
    Ok(NtfsVolumeInfo {
        bytes_per_sector: data.BytesPerSector,
        bytes_per_cluster: data.BytesPerCluster,
        bytes_per_record: data.BytesPerFileRecordSegment,
        mft_start_lcn: u64::try_from(data.MftStartLcn).unwrap_or(0),
        mft_valid_data_length: u64::try_from(data.MftValidDataLength).unwrap_or(0),
    })
}

/// Reads an active `$MFT` file record matching `frn` via `FSCTL_GET_NTFS_FILE_RECORD`.
pub fn read_mft_record_via_fsctl(
    vol: &VolumeHandle,
    frn: u64,
    rec_size: u32,
) -> Result<Option<Vec<u8>>, AppError> {
    let frn48 = frn & FRN_MASK;
    let input = NTFS_FILE_RECORD_INPUT_BUFFER {
        FileReferenceNumber: frn48 as i64,
    };
    let words = (RECORD_HDR_OFFSET + rec_size as usize + 8).div_ceil(8);
    let (mut aligned, mut ret) = (vec![0u64; words], 0u32);
    // SAFETY: `aligned` is 8-byte aligned and sized to hold `NTFS_FILE_RECORD_OUTPUT_BUFFER` + record.
    let res = unsafe {
        DeviceIoControl(
            vol.0,
            FSCTL_GET_NTFS_FILE_RECORD,
            Some((&raw const input).cast::<c_void>()),
            size_of::<NTFS_FILE_RECORD_INPUT_BUFFER>() as u32,
            Some(aligned.as_mut_ptr().cast::<c_void>()),
            (words * 8) as u32,
            Some(&raw mut ret),
            None,
        )
    };
    if let Err(err) = res {
        let code = win32_err_code(&err);
        let eof = code == ERROR_HANDLE_EOF.0 || code == ERROR_FILE_NOT_FOUND.0;
        return eof
            .then_some(None)
            .ok_or_else(|| AppError::from_win32_code(code, "FSCTL_GET_NTFS_FILE_RECORD"));
    }
    // SAFETY: `aligned` contains `words * 8` initialized bytes and slice length is capped to buffer size.
    let raw = unsafe {
        std::slice::from_raw_parts(aligned.as_ptr().cast::<u8>(), (ret as usize).min(words * 8))
    };
    let (out_frn, out_len) = (
        le_u64(raw, 0).unwrap_or(u64::MAX) & FRN_MASK,
        le_u32(raw, 8).unwrap_or(0) as usize,
    );
    let Some(rec) = out_len
        .checked_add(RECORD_HDR_OFFSET)
        .and_then(|e| raw.get(RECORD_HDR_OFFSET..e))
    else {
        return Ok(None);
    };
    let in_use = le_u16(rec, 22).is_some_and(|f| (f & 0x0001) != 0);
    Ok(
        (out_frn == frn48 && out_len >= 48 && rec.get(0..4) == Some(b"FILE") && in_use)
            .then(|| rec.to_vec()),
    )
}

fn resolve_mft_runs(vol: &VolumeHandle, info: &NtfsVolumeInfo) -> Vec<DataRun> {
    if let Ok(Some(mut rec0)) = read_mft_record_via_fsctl(vol, 0, info.bytes_per_record) {
        if apply_fixup(&mut rec0, USA_STRIDE) {
            if let Some(p) = parse_mft_record(&rec0, 0).filter(|p| !p.data_runs.is_empty()) {
                return p.data_runs;
            }
        }
    }
    let clusters = info
        .mft_valid_data_length
        .div_ceil(u64::from(info.bytes_per_cluster));
    if clusters == 0 {
        return Vec::new();
    }
    vec![DataRun {
        lcn: info.mft_start_lcn,
        cluster_count: clusters,
    }]
}

fn read_volume_chunk(handle: HANDLE, buf: &mut [u8]) -> Result<usize, AppError> {
    let mut total = 0usize;
    while total < buf.len() {
        let mut read_now = 0u32;
        let dst = Some(&mut buf[total..]);
        // SAFETY: `handle` is open and `dst` points to valid writable bytes inside `buf`.
        unsafe { ReadFile(handle, dst, Some(&raw mut read_now), None) }
            .map_err(|e| io_err(&e, "ReadFile($MFT)"))?;
        if read_now == 0 {
            break;
        }
        total += read_now as usize;
    }
    Ok(total)
}

fn process_mft_bytes<F: FnMut(ParsedMftRecord)>(
    carry: &mut Vec<u8>,
    chunk: &mut [u8],
    rec_size: usize,
    idx: &mut u64,
    on_record: &mut F,
) {
    let mut emit = |r: &mut [u8]| {
        if apply_fixup(r, USA_STRIDE) {
            if let Some(p) = parse_mft_record(r, *idx) {
                on_record(p);
            }
        }
        *idx += 1;
    };
    let mut slice = chunk;
    if !carry.is_empty() {
        let take = rec_size.saturating_sub(carry.len()).min(slice.len());
        carry.extend_from_slice(&slice[..take]);
        slice = &mut slice[take..];
        if carry.len() == rec_size {
            emit(carry);
            carry.clear();
        }
    }
    for rec in slice.chunks_exact_mut(rec_size) {
        emit(rec);
    }
    let rem = slice.len() % rec_size;
    if rem > 0 {
        carry.extend_from_slice(&slice[slice.len() - rem..]);
    }
}

/// Byte and record counters gathered during raw `$MFT` volume streaming.
#[derive(Debug, Clone, Copy, Default)]
pub struct MftStreamStats {
    pub records: u64,
    pub bytes_read: u64,
}

/// Streams and parses every valid record in `$MFT` directly from raw volume extents.
pub fn stream_mft_volume<F: FnMut(ParsedMftRecord)>(
    vol: &VolumeHandle,
    info: &NtfsVolumeInfo,
    cancel: &CancelToken,
    mut on_record: F,
) -> Result<MftStreamStats, AppError> {
    if info.bytes_per_sector < 512
        || info.bytes_per_cluster < info.bytes_per_sector
        || info.bytes_per_record < 512
    {
        return Err(AppError::Unsupported("NTFS volume geometry".into()));
    }
    let (sector, cluster, rec_size) = (
        info.bytes_per_sector as usize,
        u64::from(info.bytes_per_cluster),
        info.bytes_per_record as usize,
    );
    let chunk_cap = MFT_READ_CHUNK.div_ceil(cluster as usize) * cluster as usize;
    let (mut buf, mut carry, mut idx, mut stats) = (
        vec![0u8; chunk_cap],
        Vec::new(),
        0u64,
        MftStreamStats::default(),
    );
    let mut valid_left = if info.mft_valid_data_length > 0 {
        info.mft_valid_data_length
    } else {
        u64::MAX
    };
    for run in resolve_mft_runs(vol, info) {
        if valid_left == 0 || cancel.is_cancelled() {
            break;
        }
        let mut run_left = run.cluster_count.saturating_mul(cluster).min(valid_left);
        valid_left -= run_left;
        let offset = run.lcn.saturating_mul(cluster) as i64;
        // SAFETY: `vol.0` is an open volume handle and start offset is sector-aligned.
        unsafe { SetFilePointerEx(vol.0, offset, None, FILE_BEGIN) }
            .map_err(|e| io_err(&e, "SetFilePointerEx"))?;
        while run_left > 0 && !cancel.is_cancelled() {
            let want = (run_left as usize).min(chunk_cap);
            let read_len = want.div_ceil(sector) * sector;
            let got = read_volume_chunk(vol.0, &mut buf[..read_len])?;
            stats.bytes_read = stats.bytes_read.saturating_add(got as u64);
            let usable = got.min(want);
            if usable == 0 {
                return Ok(stats);
            }
            process_mft_bytes(
                &mut carry,
                &mut buf[..usable],
                rec_size,
                &mut idx,
                &mut |rec| {
                    stats.records = stats.records.saturating_add(1);
                    on_record(rec);
                },
            );
            run_left -= usable as u64;
            if got < read_len {
                return Ok(stats);
            }
        }
    }
    Ok(stats)
}
