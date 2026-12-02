use super::*;

#[test]
fn cli_arg_round_trips_and_rejects_corrupt_or_oversized_input() {
    let jobs = [
        AdminJob::Index,
        AdminJob::Rename {
            path: r"C:\Protected\old.txt".into(),
            new_name: "new name (1).txt".into(),
        },
        AdminJob::Op {
            kind: OpKind::Move,
            dest: Some(r"C:\Program Files\Demo".into()),
            sources: vec![r"D:\a b.txt".into(), r"D:\tiếng việt.txt".into()],
        },
    ];
    for job in jobs {
        let cli = job.encode_cli_arg().unwrap();
        assert!(!cli.contains(char::is_whitespace));
        assert_eq!(decode_cli_arg(&cli).unwrap(), job);
    }

    assert!(decode_cli_arg("").is_err());
    assert!(decode_cli_arg("--job=").is_err());
    assert!(decode_cli_arg("--job=!!!").is_err());
    assert!(decode_cli_arg("--job=a").is_err());
    assert!(decode_cli_arg(&format!("--job={}", "A".repeat(MAX_CLI_ARG_BYTES + 8))).is_err());
    let big = AdminJob::Op {
        kind: OpKind::Delete,
        dest: None,
        sources: vec!["C:\\a".repeat(200); 50],
    };
    assert!(big.encode_cli_arg().is_err());
}

#[test]
fn validate_job_checks_existence_and_rejects_unc_or_traversal() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src.txt");
    let dst = tmp.path().join("dst");
    std::fs::write(&src, b"hi").unwrap();
    std::fs::create_dir(&dst).unwrap();

    let ok_op = AdminJob::Op {
        kind: OpKind::Copy,
        dest: Some(dst.to_string_lossy().into_owned()),
        sources: vec![src.to_string_lossy().into_owned()],
    };
    assert!(validate_job(&ok_op).is_ok());

    for bad in [
        r"\\evil\share\file.txt",
        r"\\?\C:\Windows\System32\cmd.exe",
        r"relative\file.txt",
        &format!(r"{}\..\escape.txt", tmp.path().display()),
        r"C:\definitely_nonexistent_luna_path_12345.txt",
    ] {
        let job = AdminJob::Op {
            kind: OpKind::Delete,
            dest: None,
            sources: vec![bad.to_owned()],
        };
        assert!(validate_job(&job).is_err(), "must reject {bad}");
    }
    assert!(validate_job(&AdminJob::Rename {
        path: src.to_string_lossy().into_owned(),
        new_name: r"..\bad".into(),
    })
    .is_err());
}
