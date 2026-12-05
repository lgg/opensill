//! Bounded, local manifest import and export serialization.
use opensill_core::actions::Manifest;
const MANIFEST_LIMIT: usize = 128 * 1024;

pub(super) fn read_manifest(path: &std::path::Path) -> Result<Manifest, String> {
    use std::io::Read;
    let actual = crate::local_path::canonical_local(path)?;
    if !actual.is_file() {
        return Err("Choose a local manifest file".into());
    }
    let file = std::fs::File::open(&actual).map_err(|e| e.to_string())?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() {
        return Err("Choose a regular manifest file".into());
    }
    if metadata.len() == 0 || metadata.len() > MANIFEST_LIMIT as u64 {
        return Err("Manifest empty or too large".into());
    }
    let mut raw = Vec::new();
    file.take(MANIFEST_LIMIT as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|e| e.to_string())?;
    if raw.len() > MANIFEST_LIMIT {
        return Err("Manifest too large".into());
    }
    let plugin: Manifest = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    plugin.validate_authoring()?;
    Ok(plugin)
}

// Export only a manifest the importer can read. Prefer readable JSON,
// but preserve round-trip compatibility for large manifests that fit compactly.
pub(super) fn encode_manifest(manifest: &Manifest) -> Result<Vec<u8>, String> {
    manifest.validate_authoring()?;
    let pretty = serde_json::to_vec_pretty(manifest).map_err(|e| e.to_string())?;
    if pretty.len() <= MANIFEST_LIMIT {
        return Ok(pretty);
    }
    let compact = serde_json::to_vec(manifest).map_err(|e| e.to_string())?;
    if compact.len() > MANIFEST_LIMIT {
        return Err("Manifest exceeds the 128 KiB import limit; remove or shorten actions".into());
    }
    Ok(compact)
}

#[cfg(test)]
mod manifest_roundtrip_tests {
    use super::*;
    use opensill_core::actions::{self, Action, Rule};

    fn manifest(count: usize, length: usize) -> Manifest {
        Manifest {
            schema: 1,
            id: "test".into(),
            name: "Test".into(),
            version: "1".into(),
            enabled: false,
            actions: (0..count)
                .map(|i| Rule {
                    id: format!("r-{i}"),
                    name: "Copy".into(),
                    enabled: true,
                    trigger: actions::Trigger::Always,
                    action: Action::Copy {
                        template: "x".repeat(length),
                    },
                })
                .collect(),
        }
    }

    #[test]
    fn local_import_validates_opened_file_and_preserves_manifest() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("manifest.json");
        let value = manifest(1, 10);
        let bytes = encode_manifest(&value).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(read_manifest(&path).unwrap(), value);
        assert!(read_manifest(d.path()).is_err());
        assert!(read_manifest(&d.path().join("missing.json")).is_err());
        for raw in [
            vec![],
            vec![b'x'; MANIFEST_LIMIT + 1],
            b"{invalid}".to_vec(),
        ] {
            std::fs::write(&path, raw).unwrap();
            assert!(read_manifest(&path).is_err());
        }
        let mut invalid = value;
        invalid.schema = 99;
        std::fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
        assert!(read_manifest(&path).is_err());
    }

    #[test]
    fn exported_manifest_respects_import_budget() {
        let small = manifest(1, 10);
        let bytes = encode_manifest(&small).unwrap();
        assert_eq!(bytes, serde_json::to_vec_pretty(&small).unwrap());
        assert_eq!(serde_json::from_slice::<Manifest>(&bytes).unwrap(), small);
        let large = manifest(40, 4096);
        assert!(large.validate().is_ok());
        assert!(encode_manifest(&large)
            .unwrap_err()
            .contains("import limit"));
    }

    #[test]
    fn compact_export_preserves_importability_near_limit() {
        // Select the largest repeated template that fits as compact JSON.
        let mut low = 1;
        let mut high = 4096;
        while low < high {
            let mid = (low + high + 1) / 2;
            if serde_json::to_vec(&manifest(40, mid)).unwrap().len() <= MANIFEST_LIMIT {
                low = mid;
            } else {
                high = mid - 1;
            }
        }
        let value = manifest(40, low);
        assert!(serde_json::to_vec_pretty(&value).unwrap().len() > MANIFEST_LIMIT);
        let bytes = encode_manifest(&value).unwrap();
        assert!(bytes.len() <= MANIFEST_LIMIT);
        assert_eq!(serde_json::from_slice::<Manifest>(&bytes).unwrap(), value);
    }
}
