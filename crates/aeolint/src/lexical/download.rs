//! 下载词典：拉原料 → 校验 sha256 → 解开 → 编成 MeCab 格式 → 装进缓存。
//!
//! 为什么是「下原料、本地编」而不是「下成品」：
//! - 成品得有人编、有人托管；原料在 lindera.dev 上，地址与校验值都钉死了。
//! - 同一份原料 + 同一份元数据 → 编出来与内嵌那份是同一份词典，
//!   分词结果不会因为「装的方式不同」而变。
//! - 代价是下载的是原料（比成品大一半）—— 那条路（随包发成品）在
//!   issue #2 里记着，还没做。

use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};

use super::store::{self, Lang};

/// 装一套词典。装好了返回它在缓存里的位置。
pub fn install(lang: &Lang) -> Result<PathBuf> {
    let target = store::dir_for(lang);
    if store::is_complete(&target) {
        return Ok(target);
    }

    let work = std::env::temp_dir().join(format!("aeolint-dict-{}", lang.code));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).context("建临时目录失败")?;

    let tarball = work.join("source.tar.gz");
    download(lang, &tarball)?;
    let extracted = work.join("src");
    std::fs::create_dir_all(&extracted).context("建解压目录失败")?;
    untar(&tarball, &extracted)?;

    let source = extracted.join(lang.archive_dir);
    let source = match lang.src_subdir {
        Some(sub) => source.join(sub),
        None => source,
    };
    if !source.exists() {
        anyhow::bail!(
            "原料包里没有预期的词典源目录（{}）",
            source.display()
        );
    }

    // 编到临时目录，成功了再挪进缓存 —— 中途失败不会留下半套词典。
    let built = work.join("built");
    let metadata: lindera::dictionary::Metadata =
        serde_json::from_str(lang.metadata).context("词典元数据不是合法 JSON")?;
    let builder = lindera::dictionary::DictionaryBuilder::new(metadata);
    builder
        .build_dictionary(&source, &built)
        .map_err(|e| anyhow::anyhow!("编词典失败: {e:?}"))?;

    // 挪进缓存：先挪到旁边的临时名，再改名 —— 免得中途断电留下半套。
    let parent = target.parent().context("缓存目录的父目录不对")?;
    std::fs::create_dir_all(parent)
        .with_context(|| format!("建 {} 失败", parent.display()))?;
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| lang.code.to_string());
    let staging = parent.join(format!(".{name}.incoming"));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::rename(&built, &staging)
        .map_err(|e| anyhow::anyhow!("把编好的词典挪到 {} 失败: {e}", staging.display()))?;
    if target.exists() {
        std::fs::remove_dir_all(&target).ok();
    }
    std::fs::rename(&staging, &target)
        .map_err(|e| anyhow::anyhow!("把词典装进 {} 失败: {e}", target.display()))?;

    let _ = std::fs::remove_dir_all(&work);
    Ok(target)
}

/// 下载原料包并校验 sha256。
fn download(lang: &Lang, dest: &Path) -> Result<()> {
    let response = ureq::get(lang.url)
        .call()
        .with_context(|| format!("下载 {} 失败", lang.url))?;
    let mut response = response.into_reader();

    let mut hasher = Sha256::new();
    let mut file = std::fs::File::create(dest).context("建临时文件失败")?;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = response
            .read(&mut buf)
            .context("读下载内容失败")?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        std::io::Write::write_all(&mut file, &buf[..n]).context("写临时文件失败")?;
    }
    drop(file);

    let got = hex(&hasher.finalize());
    if got != lang.sha256 {
        anyhow::bail!(
            "原料包的校验值不对：期望 {}，实际 {} —— 下载的东西不是词典，别拿它编",
            lang.sha256,
            got
        );
    }
    Ok(())
}

/// sha256 的十六进制。
fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// 解开 tar.gz。
///
/// 路径要自己看着点：tar 条目里可以有 `../` 与绝对路径，解到别处就坏了。
/// 这里的原料包是校验过 sha256 的（钉死的地址 + 钉死的校验值），
/// 但仍然不写一句「来路可信所以不检查」—— 那是最容易出事的那种信任。
fn untar(tarball: &Path, dest: &Path) -> Result<()> {
    let file = std::fs::File::open(tarball).context("打开原料包失败")?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut archive = tar::Archive::new(decoder);

    for entry in archive
        .entries()
        .context("读原料包目录失败")?
    {
        let mut entry = entry.context("读原料包条目失败")?;
        let path = entry.path().context("读条目路径失败")?.into_owned();
        if path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::RootDir))
        {
            anyhow::bail!("原料包里有越界的路径：{}", path.display());
        }
        let out = dest.join(&path);
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        entry
            .unpack(&out)
            .with_context(|| format!("解开 {} 失败", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_is_rendered_in_hex() {
        assert_eq!(hex(&[0x00, 0x0f, 0xff]), "000fff");
    }
}
