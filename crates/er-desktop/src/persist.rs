use std::io;
use std::io::Write;
use std::path::Path;

pub fn save_json_atomic(path: &Path, payload: &impl serde::Serialize) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");

    let write = || -> io::Result<()> {
        let mut writer = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
        serde_json::to_writer_pretty(&mut writer, payload).map_err(|e| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("serialize payload: {e}"),
            )
        })?;
        writer.flush()
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(tmp);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Serialize;

    #[derive(Serialize)]
    struct Payload {
        version: u32,
        name: String,
    }

    #[test]
    fn round_trip_writes_readable_json_without_tmp_litter() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cache.json");
        save_json_atomic(
            &path,
            &Payload {
                version: 1,
                name: "er".into(),
            },
        )
        .unwrap();
        let content = std::fs::read_to_string(&path).unwrap();
        let back: serde_json::Value = serde_json::from_str(&content).unwrap();
        assert_eq!(back["version"], 1);
        assert_eq!(back["name"], "er");
        assert!(!path.with_extension("json.tmp").exists());
    }

    #[test]
    fn creates_parent_directories() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a").join("b").join("cache.json");
        save_json_atomic(
            &path,
            &Payload {
                version: 2,
                name: "x".into(),
            },
        )
        .unwrap();
        assert!(path.exists());
    }

    #[test]
    fn failed_rename_returns_error_and_cleans_tmp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cache.json");
        std::fs::create_dir(&path).unwrap();
        let err = save_json_atomic(
            &path,
            &Payload {
                version: 3,
                name: "y".into(),
            },
        );
        assert!(err.is_err());
        assert!(!path.with_extension("json.tmp").exists());
        assert!(path.is_dir());
    }

    struct FailsToSerialize;

    impl Serialize for FailsToSerialize {
        fn serialize<S: serde::Serializer>(&self, _s: S) -> Result<S::Ok, S::Error> {
            Err(serde::ser::Error::custom("nope"))
        }
    }

    #[test]
    fn serialize_failure_cleans_up_the_tmp_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cache.json");
        assert!(save_json_atomic(&path, &FailsToSerialize).is_err());
        assert!(!path.with_extension("json.tmp").exists());
        assert!(!path.exists());
    }

    #[test]
    fn failed_parent_creation_returns_error() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("blocker");
        std::fs::write(&blocker, "file").unwrap();
        let path = blocker.join("cache.json");
        let err = save_json_atomic(
            &path,
            &Payload {
                version: 4,
                name: "z".into(),
            },
        );
        assert!(err.is_err());
        assert!(!path.with_extension("json.tmp").exists());
    }
}
