//! 词典的存放处：缓存目录、怎么找、怎么下。
//!
//! 为什么要单独一层：词典是**唯一**要按语言付钱的东西（中文 28.8 MB、
//! 日文 45.3 MB、韩文 81.6 MB），所以「装哪几种」必须是一个显式的决定，
//! 而不是编译期顺手带上的。
//!
//! 两条路：
//! - **下载**（默认）：`aeolint download --zh --ja --ko` 把词典装到
//!   `~/.cache/aeolint/dictionaries/<lang>/`，运行时从那儿 mmap。
//! - **内嵌**（可选 cargo feature）：词典编译进二进制，自包含、没有下载，
//!   代价是二进制大两个数量级（208 MB）。
//!
//! 两者可以并存：缓存里有就用缓存的，没有就回落内嵌那份。

use std::path::{Path, PathBuf};

use super::config::TokenizerFamily;

/// 一种语言的词典。
///
/// `url` / `sha256` / `src_subdir` 与 lindera 自己的构建脚本一致 ——
/// 同一份原料、同一个校验值，编出来的词典与内嵌那份是同一份。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lang {
    /// 语言码（目录名、query 的语言）。
    pub code: &'static str,
    /// lindera 词典的种类名（`embedded://<kind>`）。
    pub kind: &'static str,
    /// 原料包的地址。
    pub url: &'static str,
    /// 原料包的 sha256 —— 下载后必须对得上。
    pub sha256: &'static str,
    /// 原料包解开后的顶层目录名。
    pub archive_dir: &'static str,
    /// 词典源文件在顶层目录下的子目录（没有就是顶层本身）。
    pub src_subdir: Option<&'static str>,
    /// 词典的元数据（构建时要读）。
    pub metadata: &'static str,
    /// 这门语言用哪个分词器家族。
    pub family: TokenizerFamily,
}

/// 中文 —— jieba。
pub const ZH: Lang = Lang {
    code: "zh",
    kind: "jieba",
    url: "https://lindera.dev/mecab-jieba-0.1.3.tar.gz",
    sha256: "c5bc9490ba6c86f217f644424953257bd5661995c4da5a562698ee5364fca2e1",
    archive_dir: "mecab-jieba-0.1.3",
    src_subdir: Some("dict-src"),
    metadata: include_str!("meta/jieba.json"),
    family: TokenizerFamily::Chinese,
};

/// 日文 —— ipadic。
pub const JA: Lang = Lang {
    code: "ja",
    kind: "ipadic",
    url: "https://lindera.dev/mecab-ipadic-2.7.0-20250920.tar.gz",
    sha256: "a7ba9f645ffe7094e56ae1c4a81d100df8fbb1e28bbe1792622e9728e162db3d",
    archive_dir: "mecab-ipadic-2.7.0-20250920",
    src_subdir: None,
    metadata: include_str!("meta/ipadic.json"),
    family: TokenizerFamily::Japanese,
};

/// 韩文 —— ko-dic。
pub const KO: Lang = Lang {
    code: "ko",
    kind: "ko-dic",
    url: "https://lindera.dev/mecab-ko-dic-2.1.1-20180720.tar.gz",
    sha256: "fd62d3d6d8fa85145528065fabad4d7cb20f6b2201e71be4081a4e9701a5b330",
    archive_dir: "mecab-ko-dic-2.1.1-20180720",
    src_subdir: None,
    metadata: include_str!("meta/ko-dic.json"),
    family: TokenizerFamily::Korean,
};

/// 中文备选 —— cc-cedict。
///
/// jieba 对网络新词与专有名词切得更细，cedict 覆盖更广 —— 同一语言的
/// 两套切法。今天**没有开关选它**（见 issue #2），所以它不在下载清单里；
/// 内嵌那份也还留着，等「摘掉还是给个开关」拍板。
pub const ZH_CEDICT: Lang = Lang {
    code: "zh",
    kind: "cc-cedict",
    url: "https://lindera.dev/CC-CEDICT-MeCab-0.1.0-20261021.tar.gz",
    sha256: "82ba796fc97b66cae97957855a583fded076f9cdbe0ad0c997f8293fe1bd7a7f",
    archive_dir: "CC-CEDICT-MeCab-0.1.0-20261021",
    src_subdir: None,
    metadata: include_str!("meta/cc-cedict.json"),
    family: TokenizerFamily::ChineseCedict,
};

/// 能下载的语言（按语言码）。
pub const DOWNLOADABLE: &[Lang] = &[ZH, JA, KO];

/// 我们知道的全部词典。
///
/// 注册分词器时按这个顺序来 —— 每种语言一套，缺哪套就少注册哪个。
pub const ALL: &[Lang] = &[ZH, JA, KO, ZH_CEDICT];

/// 词典缓存的根目录。
///
/// `XDG_CACHE_HOME` 优先，没有就用 `~/.cache` —— 与 x-cmd 的习惯一致。
pub fn cache_root() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            home.join(".cache")
        });
    base.join("aeolint").join("dictionaries")
}

/// 这门语言要哪套词典（不要词典的语言返回 None —— 拉丁字母用 simple 分词器）。
pub fn dictionary_for(code: &str) -> Option<&'static Lang> {
    match code {
        "zh" => Some(&ZH),
        "ja" => Some(&JA),
        "ko" => Some(&KO),
        _ => None,
    }
}

/// 某语言词典的目录。
pub fn dir_for(lang: &Lang) -> PathBuf {
    cache_root().join(lang.code)
}

/// 这套词典装好了没有。
///
/// 看 `dict.trie` 在不在 —— 那是词典的入口文件，没有它这套词典不完整。
pub fn is_installed(lang: &Lang) -> bool {
    dir_for(lang).join("dict.trie").exists()
}

/// 词典的加载地址：缓存里有就用缓存的，否则回落内嵌那份。
///
/// 返回 `None` 表示两处都没有 —— 调用方要报一句「没装」，
/// 而不是静默地把那门语言的分词器跳过（跳过了，报告就会说「站内没有这篇」，
/// 而其实有）。
pub fn uri_for(lang: &Lang) -> Option<String> {
    if is_installed(lang) {
        let dir = dir_for(lang);
        return Some(format!("file://{}", dir.display()));
    }
    embedded_uri(lang)
}

/// 内嵌词典的地址（编译期没带这份词典就是没有）。
pub fn embedded_uri(lang: &Lang) -> Option<String> {
    match lang.kind {
        "jieba" => {
            #[cfg(feature = "embed-jieba")]
            {
                return Some("embedded://jieba".to_string());
            }
        }
        "cc-cedict" => {
            #[cfg(feature = "embed-cc-cedict")]
            {
                return Some("embedded://cc-cedict".to_string());
            }
        }
        "ipadic" => {
            #[cfg(feature = "embed-ipadic")]
            {
                return Some("embedded://ipadic".to_string());
            }
        }
        "ko-dic" => {
            #[cfg(feature = "embed-ko-dic")]
            {
                return Some("embedded://ko-dic".to_string());
            }
        }
        _ => {}
    }
    None
}

/// 这套词典有没有内嵌的版本。
pub fn has_embedded(lang: &Lang) -> bool {
    embedded_uri(lang).is_some()
}

/// 词典文件的名字（词典的构成）。
pub const DICT_FILES: &[&str] = &[
    "dict.trie",
    "dict.vals",
    "dict.valsidx",
    "dict.words",
    "dict.wordsidx",
    "matrix.mtx",
    "char_def.bin",
    "unk.bin",
    "metadata.json",
];

/// 缓存目录里这套词典齐不齐。
pub fn is_complete(dir: &Path) -> bool {
    DICT_FILES
        .iter()
        .all(|name| dir.join(name).exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_downloadable_language_has_a_sha256() {
        for lang in DOWNLOADABLE {
            assert_eq!(lang.sha256.len(), 64, "{} 的 sha256 不对", lang.code);
            assert!(lang.url.starts_with("https://"), "{} 的地址不是 https", lang.code);
        }
    }

    #[test]
    fn the_metadata_is_valid_json_with_a_name() {
        for lang in DOWNLOADABLE {
            let v: serde_json::Value =
                serde_json::from_str(lang.metadata).expect("metadata 是合法 JSON");
            assert!(v.get("name").is_some(), "{} 的 metadata 缺 name", lang.code);
        }
    }
}
