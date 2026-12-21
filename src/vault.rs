//! Explicit CSV import only. No browser profiles or saved credentials are read.
use std::{collections::BTreeMap, fs, path::Path};
use windows::{
    Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::*,
    },
    core::PCWSTR,
};
use zeroize::{Zeroize, Zeroizing};
type Entries = BTreeMap<String, BTreeMap<String, String>>;
fn protect(bytes: &[u8], seal: bool) -> Result<Zeroizing<Vec<u8>>, ()> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into().map_err(|_| ())?,
        pbData: bytes.as_ptr() as *mut _,
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if seal {
            CryptProtectData(
                &input,
                PCWSTR::null(),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
        .map_err(|_| ())?;
        let slice = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let result = Zeroizing::new(slice.to_vec());
        slice.zeroize();
        let _ = LocalFree(Some(HLOCAL(out.pbData.cast())));
        Ok(result)
    }
}
pub struct Vault(Entries);
impl Drop for Vault {
    fn drop(&mut self) {
        for group in self.0.values_mut() {
            for pass in group.values_mut() {
                pass.zeroize()
            }
        }
    }
}
impl Vault {
    pub fn open(path: &Path) -> Result<Self, ()> {
        match fs::read(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self(Entries::new())),
            Ok(bytes) => serde_json::from_slice(&protect(&bytes, false)?)
                .map(Self)
                .map_err(|_| ()),
            _ => Err(()),
        }
    }
    pub fn list(&self) -> Vec<(&str, &str)> {
        self.0
            .iter()
            .flat_map(|(site, group)| group.keys().map(move |user| (site.as_str(), user.as_str())))
            .collect()
    }
    pub fn entry(&self, n: usize) -> Option<&str> {
        let (site, user) = *self.list().get(n)?;
        Some(&self.0[site][user])
    }
    pub fn import(&mut self, path: &Path, text: &str) -> Result<(usize, usize), ()> {
        let mut reader = csv::ReaderBuilder::new()
            .flexible(true)
            .from_reader(text.as_bytes());
        let heads = reader.headers().map_err(|_| ())?;
        let field = |k: &str| {
            heads
                .iter()
                .position(|v| v.eq_ignore_ascii_case(k))
                .ok_or(())
        };
        let (url, user, password) = (field("url")?, field("username")?, field("password")?);
        let (mut added, mut skipped) = (0, 0);
        for row in reader.records() {
            let row = row.map_err(|_| ())?;
            let (Some(site), Some(name), Some(pass)) =
                (row.get(url), row.get(user), row.get(password))
            else {
                skipped += 1;
                continue;
            };
            if !super::http(site) || pass.is_empty() {
                skipped += 1;
                continue;
            }
            let origin = url::Url::parse(site)
                .map_err(|_| ())?
                .origin()
                .ascii_serialization();
            let group = self.0.entry(origin).or_default();
            if group.contains_key(name) {
                skipped += 1;
                continue;
            }
            group.insert(name.to_owned(), pass.to_owned());
            added += 1;
        }
        if added > 0 {
            let data = Zeroizing::new(serde_json::to_vec(&self.0).map_err(|_| ())?);
            let file = tempfile::NamedTempFile::new_in(path.parent().ok_or(())?).map_err(|_| ())?;
            fs::write(file.path(), protect(&data, true)?.as_slice()).map_err(|_| ())?;
            file.persist(path).map_err(|_| ())?;
        }
        Ok((added, skipped))
    }
}
#[test]
fn roundtrip() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("vault");
    let text = "name,url,username,password\nDemo,https://example.org/login,demo,\"dummy,test\"\nDemo,file:///a,invalid,test\n";
    assert_eq!(Vault::open(&p).unwrap().import(&p, text), Ok((1, 1)));
    assert!(!String::from_utf8_lossy(&fs::read(&p).unwrap()).contains("dummy,test"));
    let mut v = Vault::open(&p).unwrap();
    assert_eq!(v.entry(0), Some("dummy,test"));
    assert_eq!(v.import(&p, text), Ok((0, 2)));
}
