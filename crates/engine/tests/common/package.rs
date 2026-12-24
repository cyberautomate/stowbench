//! Makes small 3MF files for tests.

use std::io::{Cursor, Write};

use stowbench_engine::{OpenError, Opened};
use zip::write::SimpleFileOptions;

const CORE: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";
const PRODUCTION: &str = "http://schemas.microsoft.com/3dmanufacturing/production/2015/06";

pub fn archive(files: &[(&str, &str)]) -> Vec<u8> {
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in files {
        archive
            .start_file(*name, SimpleFileOptions::default())
            .unwrap();
        archive.write_all(text.as_bytes()).unwrap();
    }
    archive.finish().unwrap().into_inner()
}

pub fn open(files: &[(&str, &str)]) -> Result<Opened, OpenError> {
    super::open_as("thing.3mf", archive(files))
}

pub fn model(attributes: &str, objects: &str, build: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="{CORE}" xmlns:p="{PRODUCTION}" {attributes}>
<metadata name="Title">a &amp; b</metadata>
<resources>{objects}</resources><build>{build}</build></model>"#
    )
}

pub fn borrowed<'a>(files: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
    files
        .iter()
        .map(|(name, text)| (*name, text.as_str()))
        .collect()
}
