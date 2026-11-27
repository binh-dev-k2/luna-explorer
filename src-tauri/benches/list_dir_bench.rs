use criterion::{black_box, criterion_group, criterion_main, Criterion};
use luna_explorer_lib::fs::list::{stream_dir_sync, BATCH_SIZE};
use luna_explorer_lib::model::CancelToken;
use std::fs::File;
use tempfile::tempdir;

fn bench_system32(c: &mut Criterion) {
    let sys32 = r"C:\Windows\System32";
    c.bench_function("list_dir_system32", |b| {
        b.iter(|| {
            let token = CancelToken::new();
            let mut total = 0usize;
            let _ = stream_dir_sync(black_box(sys32), 1, BATCH_SIZE, &token, |batch| {
                total += batch.entries.len();
                Ok(())
            });
            black_box(total)
        });
    });
}

fn bench_temp_2000(c: &mut Criterion) {
    let dir = tempdir().expect("create temp dir");
    for i in 0..2000 {
        let _ = File::create(dir.path().join(format!("bench_{i:04}.txt")));
    }
    let path = dir.path().to_string_lossy().to_string();
    c.bench_function("list_dir_2000_files", |b| {
        b.iter(|| {
            let token = CancelToken::new();
            let mut total = 0usize;
            let _ = stream_dir_sync(black_box(&path), 1, BATCH_SIZE, &token, |batch| {
                total += batch.entries.len();
                Ok(())
            });
            black_box(total)
        });
    });
}

criterion_group!(benches, bench_system32, bench_temp_2000);
criterion_main!(benches);
