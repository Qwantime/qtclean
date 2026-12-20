use super::{Entry, metadata_stamp, old, regular};
use sha2::{Digest, Sha512};
use std::{
    fs,
    io::{self, Read},
    path::Path,
};
use walkdir::WalkDir;
fn key(root: &Path, p: &Path) -> Option<String> {
    let v: Vec<_> = p
        .strip_prefix(root)
        .ok()?
        .iter()
        .map(|s| s.to_str())
        .collect::<Option<_>>()?;
    if v.len() != 3 || v[0].len() != 2 || v[1].len() != 2 || v[2].len() != 124 {
        return None;
    }
    let hash = v.join("");
    hash.bytes()
        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        .then_some(hash)
}
pub(super) fn candidates(home: &Path, root: &Path, cutoff: u64) -> io::Result<Vec<Entry>> {
    if root != home.join(".npm/_cacache/content-v2/sha512") {
        return Err(io::Error::other(
            "путь не принадлежит хранилищу npm пользователя",
        ));
    }
    let mut result = Vec::new();
    for item in WalkDir::new(root)
        .min_depth(3)
        .max_depth(3)
        .follow_root_links(false)
        .same_file_system(true)
    {
        let e = item?;
        let p = e.path();
        if e.file_type().is_file() && key(root, p).is_some() && old(p, cutoff) {
            result.push(Entry {
                path: p.into(),
                bytes: e.metadata()?.len(),
                stamp: metadata_stamp(p)?,
            });
        }
    }
    Ok(result)
}
pub(super) fn verify(root: &Path, p: &Path) -> io::Result<()> {
    regular(p)?;
    let expected = key(root, p).ok_or_else(|| io::Error::other("неверная сигнатура npm"))?;
    let mut file = fs::File::open(p)?;
    let mut hash = Sha512::new();
    let mut buffer = [0u8; 65536];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    if crate::model::hex(hash.finalize()) != expected {
        return Err(io::Error::other("контрольная сумма npm не совпала"));
    }
    Ok(())
}
