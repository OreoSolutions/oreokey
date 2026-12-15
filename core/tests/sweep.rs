use std::{fs, process::Command};
#[test]
fn refuses_to_truncate_dictionary_or_existing_output() {
    let dir = std::env::temp_dir().join(format!("oreokey-sweep-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let input = dir.join("dictionary.txt");
    let alias = dir.join("alias");
    let output = dir.join("errors.jsonl");
    fs::write(&input, "việt").unwrap();
    fs::hard_link(&input, &alias).unwrap();
    fs::write(&output, "previous").unwrap();
    let run = |path: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_sweep"))
            .arg(&input)
            .arg("--out")
            .arg(path)
            .output()
            .unwrap()
            .status
            .success()
    };
    for file in [&input, &alias, &output] {
        assert!(!run(file));
    }
    #[cfg(unix)]
    {
        let link = dir.join("symlink");
        std::os::unix::fs::symlink(&input, &link).unwrap();
        assert!(!run(&link));
    }
    assert_eq!(fs::read_to_string(&input).unwrap(), "việt");
    assert_eq!(fs::read_to_string(&output).unwrap(), "previous");
    assert!(run(&dir.join("ok")));
    fs::write(&input, "# empty").unwrap();
    assert!(!run(&dir.join("empty")));
    fs::remove_dir_all(dir).unwrap();
}
