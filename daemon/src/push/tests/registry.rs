use std::path::Path;

use super::super::registry::{DeviceError, DeviceRegistry};
use super::support::Dir;

fn assert_bad_registrations(registry: &DeviceRegistry) {
    assert!(matches!(
        registry.register("ios", "device-token-1234"),
        Err(DeviceError::UnsupportedPlatform(_))
    ));
    assert!(matches!(
        registry.register("android", "bad token"),
        Err(DeviceError::InvalidToken(_))
    ));
    assert!(matches!(
        registry.register("android", "short"),
        Err(DeviceError::InvalidToken(_))
    ));
}

fn assert_registry_file(dir: &Path, registry: &DeviceRegistry, view_id: &str) {
    let view = registry
        .register("android", "device-token-1234")
        .expect("re-register");
    assert_eq!(view.id, view_id);
    assert_eq!(registry.list().expect("list").len(), 1);
    assert!(!view.to_json().to_string().contains("device-token-1234"));
    let path = dir.join("push/devices.json");
    let text = std::fs::read_to_string(&path).expect("file");
    assert!(text.contains("device-token-1234"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}

fn assert_corruption_fails_closed(dir: &Path) {
    let path = dir.join("push/devices.json");
    std::fs::write(&path, "{not json").expect("corrupt");
    let broken = DeviceRegistry::open(dir);
    assert!(matches!(
        broken.register("android", "another-token-5678"),
        Err(DeviceError::Unavailable(_))
    ));
    assert!(broken.list().is_err());
    assert_eq!(std::fs::read_to_string(&path).expect("kept"), "{not json");
}

#[test]
fn registry_validates_tokens_and_fails_closed_on_corruption() {
    let dir = Dir::new("registry");
    let registry = DeviceRegistry::open(Path::new(&dir.0));
    assert_bad_registrations(&registry);
    let view = registry
        .register("android", "device-token-1234")
        .expect("register");
    assert!(!view.to_json().to_string().contains("device-token-1234"));
    assert_registry_file(&dir.0, &registry, &view.id);
    assert_corruption_fails_closed(&dir.0);
}
