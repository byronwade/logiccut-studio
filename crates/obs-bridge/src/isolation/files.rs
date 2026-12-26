//! Only the app-generated master basename and angle numbers can resolve to
//! media. No user path or location from a journal is ever followed.
use super::*;
use std::fs;
use std::io::{Read, Write};

pub(super) const MAX_BYTES: usize = 16 * 1024 * 1024;
/// A sample of each file of a take. The program is number 0.
pub(super) type Contents = BTreeMap<u8, digest::Content>;
// Size, modification time and a sample of the content identify a recording
// without re-reading hours of media on Stop. Never trust a filename in the
// journal. Takes from older versions have no sample. Samples are saved beside
// the layout, because older versions refuse a layout with an unknown field.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Stamp {
    bytes: u64,
    modified_ns: u64,
    #[serde(default, skip_serializing)]
    pub(super) content: Option<digest::Content>,
}

impl Stamp {
    pub(super) fn read(path: &Path) -> Result<Self> {
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_file() || metadata.len() == 0 {
            return Err(Error::State(
                "Recording file is empty or redirected.".into(),
            ));
        }
        let modified_ns = metadata
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|duration| u64::try_from(duration.as_nanos()).ok())
            .ok_or_else(|| Error::State("Recording modification time is unavailable.".into()))?;
        Ok(Self {
            bytes: metadata.len(),
            modified_ns,
            content: None,
        })
    }
    /// An unreadable sample must not cost the person the whole layout.
    pub(super) fn sealed(path: &Path) -> Result<Self> {
        let mut stamp = Self::read(path)?;
        stamp.content = digest::sample(path).ok();
        Ok(stamp)
    }
    /// The content decides. A backup or a FAT drive rounds the time of an
    /// unchanged file. Only takes with no sample rely on the exact time.
    pub(super) fn compare(self, path: &Path) -> Kept {
        let now = match Self::read(path) {
            Ok(now) => now,
            Err(e) => return Kept::failed(&e),
        };
        let same = now.bytes == self.bytes
            && match self.content {
                None => now.modified_ns == self.modified_ns,
                Some(saved) => match digest::sample(path) {
                    Ok(now) => now == saved,
                    Err(e) => return Kept::failed(&e.into()),
                },
            };
        if same {
            Kept::Same
        } else {
            Kept::Changed
        }
    }
}

/// A file that is in use, or that Windows will not read, has not been replaced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kept {
    Same,
    Changed,
    Busy,
    Unread,
}
impl Kept {
    fn failed(e: &Error) -> Self {
        match e {
            // Another program has the file, or a part of it, for itself.
            Error::Io(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)) => {
                Self::Busy
            }
            e if busy(e) => Self::Unread,
            _ => Self::Changed,
        }
    }
}
fn busy(e: &Error) -> bool {
    matches!(e, Error::Io(e) if e.kind() != std::io::ErrorKind::NotFound)
}

#[derive(Debug, Clone)]
pub(super) struct Files {
    pub(super) master: PathBuf,
    pub(super) folder: PathBuf,
    pin: PathBuf,
}

fn checked_folder(parent: &Path, leaf: &str, create: bool) -> Result<PathBuf> {
    let path = parent.join(leaf);
    let real = parent.canonicalize()?;
    if create {
        match fs::create_dir(&path) {
            Ok(()) => {}
            Err(e) if leaf == "isolated" && e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    let m = fs::symlink_metadata(&path)?;
    // Windows treats "isolated" and "Isolated" as one folder. A link still
    // resolves to another parent or another name.
    let resolved = path.canonicalize()?;
    let named = resolved.file_name().is_some_and(|name| {
        name == leaf || cfg!(windows) && name.eq_ignore_ascii_case(leaf)
    });
    if !m.is_dir() || !named || resolved.parent() != Some(real.as_path()) {
        return Err(Error::Invalid(
            "The separate feeds folder was redirected.".into(),
        ));
    }
    Ok(path)
}
impl Files {
    pub(super) fn create(plan: &pick::Plan) -> Result<Self> {
        let root = plan
            .path
            .parent()
            .ok_or_else(|| Error::Invalid("Missing recording directory.".into()))?;
        let parent = checked_folder(root, "isolated", true)?;
        let folder = checked_folder(&parent, &plan.id.to_string(), true)?;
        let pin = folder.canonicalize()?;
        Ok(Self {
            master: plan.path.clone(),
            folder,
            pin,
        })
    }
    pub(super) fn angle(&self, n: u8) -> PathBuf {
        self.folder.join(format!("feed-{n:02}.mkv"))
    }
    pub(super) fn journal(&self) -> PathBuf {
        self.folder.join("capture.json")
    }
    fn check_parent(&self, path: &Path) -> Result<()> {
        if path.parent() != Some(self.folder.as_path()) || self.folder.canonicalize()? != self.pin {
            return Err(Error::State(
                "The separate recording folder changed.".into(),
            ));
        }
        Ok(())
    }
    pub(super) fn assert_new(&self, path: &Path) -> Result<()> {
        self.check_parent(path)?;
        #[cfg(windows)]
        validate_output_path(path)?;
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
            _ => Err(Error::State("An isolated recording already exists.".into())),
        }
    }
    pub(super) fn media(&self, path: &Path) -> Result<Stamp> {
        self.inside(path)?;
        Stamp::sealed(path)
    }
    pub(super) fn keeps(&self, path: &Path, saved: Stamp) -> Kept {
        match self.inside(path) {
            Ok(_) => saved.compare(path),
            Err(e) => Kept::failed(&e),
        }
    }
    pub(super) fn inside(&self, path: &Path) -> Result<Stamp> {
        self.check_parent(path)?;
        let stamp = Stamp::read(path)?;
        if path.canonicalize()?.parent() != Some(self.pin.as_path()) {
            return Err(Error::State(
                "An isolated file moved outside its recording folder.".into(),
            ));
        }
        Ok(stamp)
    }
    pub(super) fn save(&self, doc: &journal::Receipt) -> Result<()> {
        let path = self.journal();
        self.assert_new(&path)?;
        let bytes = serde_json::to_vec(doc)?;
        if bytes.len() > MAX_BYTES {
            return Err(Error::State("The layout history is too large.".into()));
        }
        // First, so a saved layout has them. Without them the exact time decides.
        let _ = self.write("samples.json", &serde_json::to_vec(&doc.contents())?);
        self.write("capture.json", &bytes)
    }
    fn write(&self, name: &str, bytes: &[u8]) -> Result<()> {
        self.assert_new(&self.folder.join(name))?;
        let mut staging = tempfile::NamedTempFile::new_in(&self.pin)?;
        staging.write_all(bytes)?;
        staging.as_file().sync_all()?;
        self.check_parent(&self.folder.join(name))?;
        staging
            .persist_noclobber(self.pin.join(name))
            .map_err(|e| e.error)?;
        Ok(())
    }
    /// The take's own folder, without following a redirected one.
    pub(super) fn locate(root: &Path, id: Uuid) -> Result<Option<Self>> {
        let key = id.to_string();
        // A link whose target is gone is still there, and still not followed.
        match fs::symlink_metadata(root.join("isolated").join(&key)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            other => other?,
        };
        let folder = checked_folder(root, "isolated", false)
            .and_then(|parent| checked_folder(&parent, &key, false))
            .map_err(|_| recover::take(recover::FOLDER))?;
        Ok(Some(Self {
            master: PathBuf::new(),
            pin: folder.canonicalize()?,
            folder,
        }))
    }
    /// The saved layout, only when every part of it is usable.
    pub(super) fn history(&self, id: Uuid) -> Result<Option<journal::Receipt>> {
        let path = self.journal();
        if !path.try_exists()? {
            return Ok(None);
        }
        match self.parse(&path) {
            Ok(doc)
                if doc.id == id
                    && matches!(doc.extension.as_str(), "mp4" | "mkv" | "mov")
                    && doc.usable(self) =>
            {
                Ok(Some(doc))
            }
            Err(e) if busy(&e) => Err(recover::take(recover::BUSY)),
            _ => Err(recover::take(recover::HISTORY)),
        }
    }
    fn parse(&self, path: &Path) -> Result<journal::Receipt> {
        let mut doc: journal::Receipt = serde_json::from_slice(&self.text(path)?)?;
        let samples = match self.text(&self.folder.join("samples.json")) {
            Ok(data) => serde_json::from_slice(&data).ok(),
            Err(e) if busy(&e) => return Err(e),
            // Takes from older versions have none.
            Err(Error::Io(_)) => Some(Contents::new()),
            Err(_) => None,
        };
        doc.unsure = samples.is_none();
        doc.recall(&samples.unwrap_or_default());
        Ok(doc)
    }
    fn text(&self, path: &Path) -> Result<Vec<u8>> {
        let too_large = || Error::Invalid("Unexpected recording history size.".into());
        if self.inside(path)?.bytes > MAX_BYTES as u64 {
            return Err(too_large());
        }
        let mut data = vec![];
        fs::File::open(path)?
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut data)?;
        if data.len() > MAX_BYTES {
            return Err(too_large());
        }
        Ok(data)
    }
    pub(super) fn read(
        root: &Path,
        id: Uuid,
        gate: &RecordingGate,
    ) -> Result<Option<(Self, journal::Receipt)>> {
        let Some(mut files) = Self::locate(root, id)? else {
            return Ok(None);
        };
        let Some(doc) = files.history(id)? else {
            return Ok(None);
        };
        files.master = root.join(format!("{id}.{}", doc.extension));
        if fs::symlink_metadata(&files.master)
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            return Err(recover::take(recover::GONE));
        }
        if gate.writing(&files.master) {
            gate.check_path(&files.master)?;
        }
        // The details say the program finished. Being held open says nothing.
        if fs::File::open(files.master.with_extension("studio.json")).is_err_and(|e| busy(&e.into()))
        {
            return Err(recover::take(recover::BUSY));
        }
        gate.check_path(&files.master)
            .and_then(|()| recording::verify_media(&files.master))
            .map_err(|_| recover::take(recover::UNCONFIRMED))?;
        match doc.program_file.compare(&files.master) {
            Kept::Same => Ok(Some((files, doc))),
            Kept::Changed => Err(recover::take(recover::PROGRAM)),
            Kept::Busy | Kept::Unread => Err(recover::take(recover::BUSY)),
        }
    }
}
