use super::CanonicalRoProjectV3;
use sha2::{Digest, Sha256};
const PAYLOAD_DOMAIN: &[u8] = b"tachiko.portable-package/v1\0tachiko.roproj/v3\0";
const PAYLOAD_V4_DOMAIN: &[u8] = b"tachiko.portable-package/v1\0tachiko.roproj/v4\0";
/// Calculate the Accepted exact-payload root for a canonical `.roproj/v3` tree.
#[must_use]
pub fn payload_root(tree: &CanonicalRoProjectV3) -> [u8; 32] {
    calculate_payload_root(
        tree_version(tree),
        tree.files().iter().map(|file| (file.path(), file.bytes())),
    )
}

pub(super) fn tree_version(tree: &CanonicalRoProjectV3) -> u32 {
    crate::roproj::v3::manifest_version(tree.files()[0].bytes()).expect("canonical tree version")
}

fn calculate_payload_root<'a>(
    version: u32,
    files: impl IntoIterator<Item = (&'a str, &'a [u8])>,
) -> [u8; 32] {
    let mut root = Sha256::new();
    root.update(if version == 3 {
        PAYLOAD_DOMAIN
    } else {
        PAYLOAD_V4_DOMAIN
    });
    for (path, body) in files {
        let mut leaf = Sha256::new();
        leaf.update(path.as_bytes());
        leaf.update([0]);
        leaf.update(body);
        root.update(leaf.finalize());
    }
    root.finalize().into()
}

pub(super) fn payload_root_from_files(files: &[(String, Vec<u8>)], version: u32) -> [u8; 32] {
    calculate_payload_root(
        version,
        files
            .iter()
            .map(|(path, body)| (path.as_str(), body.as_slice())),
    )
}
