use rand::TryRngCore;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use zip::{ZipWriter, ZipArchive, write::SimpleFileOptions, CompressionMethod};
use walkdir::WalkDir;

struct ArchiveStage {
    path: PathBuf,
    published: bool,
}

impl ArchiveStage {
    fn create(parent: &Path) -> io::Result<(Self, File)> {
        for _ in 0..16 {
            let mut bytes = [0; 16];
            rand::rngs::OsRng.try_fill_bytes(&mut bytes).map_err(io::Error::other)?;
            let path = parent.join(format!(".zip-{:032x}.tmp", u128::from_be_bytes(bytes)));
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => return Ok((Self { path, published: false }, file)),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::new(ErrorKind::AlreadyExists, "could not create ZIP staging file"))
    }

    fn publish(mut self, target: &Path) -> io::Result<()> {
        fs::rename(&self.path, target)?;
        self.published = true;
        Ok(())
    }
}

impl Drop for ArchiveStage {
    fn drop(&mut self) {
        if !self.published {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub fn zip_folder(source: &str, target: &str) -> std::io::Result<()> {
    let target_path = Path::new(target);
    let target_name = target_path.file_name()
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "ZIP target has no file name"))?;
    let parent = target_path.parent().filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new(".")).canonicalize()?;
    let target_path = parent.join(target_name);
    let existing_output = match fs::symlink_metadata(&target_path) {
        Ok(metadata) if metadata.is_file() => Some(target_path.canonicalize()?),
        Ok(_) => Some(target_path.clone()),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };

    let (stage, file) = ArchiveStage::create(&parent)?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .unix_permissions(0o755);

    let src_path = Path::new(source);
    if src_path.is_file() {
        let fname = src_path.file_name().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("zip: source path has no file name: {}", source))
        })?;
        let fname = fname.to_str().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("zip: source path is not valid UTF-8: {}", source))
        })?;
        zip.start_file(fname, options)?;
        let mut f = std::fs::File::open(src_path)?;
        std::io::copy(&mut f, &mut zip)?;
    } else {
        let src_path = src_path.canonicalize()?;
        for entry in WalkDir::new(&src_path) {
            let entry = entry.map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
            let path = entry.path();
            let name = path.strip_prefix(&src_path)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;

            if name.as_os_str().is_empty() { continue; }

            if path == stage.path || existing_output.as_deref() == Some(path)
                || path.file_name().is_some_and(|name| name == ".pax_token")
            {
                continue;
            }

            let name_str = name.to_str()
                .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("zip: entry path is not valid UTF-8: {}", path.display())))?
                .replace('\\', "/");

            if path.is_file() {
                zip.start_file(&name_str, options)?;
                let mut f = std::fs::File::open(path)?;
                std::io::copy(&mut f, &mut zip)?;
            } else {
                let dir_name = format!("{}/", name_str);
                zip.add_directory(&dir_name, options)?;
            }
        }
    }
    drop(zip.finish()?);
    stage.publish(&target_path)
}

pub fn unzip_archive(zip_file: &str, dest_dir: &str) -> std::io::Result<()> {
    let file = std::fs::File::open(zip_file)?;
    let mut archive = ZipArchive::new(file)?;
    std::fs::create_dir_all(dest_dir)?;

    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        let outpath = match file.enclosed_name() {
            Some(path) => Path::new(dest_dir).join(path),
            None => continue,
        };

        if file.name().ends_with('/') {
            std::fs::create_dir_all(&outpath)?;
        } else {
            if let Some(p) = outpath.parent() {
                if !p.exists() {
                    std::fs::create_dir_all(p)?;
                }
            }
            let mut outfile = std::fs::File::create(&outpath)?;
            std::io::copy(&mut file, &mut outfile)?;
        }
    }
    Ok(())
}
