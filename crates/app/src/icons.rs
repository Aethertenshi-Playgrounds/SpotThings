use std::path::Path;

use iced::widget::{Svg, svg};
use iced::{Color, Length};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    App,
    TerminalApp,
    Folder,
    Image,
    Video,
    Audio,
    Document,
    Code,
    Archive,
    GenericFile,
}

pub fn classify_file(path: &Path, is_dir: bool) -> IconKind {
    if is_dir {
        return IconKind::Folder;
    }

    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return IconKind::GenericFile;
    };

    match ext.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" | "heic" | "tiff"
        | "tif" | "avif" | "raw" => IconKind::Image,
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "flv" | "m4v" | "wmv" => IconKind::Video,
        "mp3" | "flac" | "wav" | "ogg" | "m4a" | "aac" | "opus" | "wma" => IconKind::Audio,
        "pdf" | "doc" | "docx" | "odt" | "rtf" | "xls" | "xlsx" | "ods" | "ppt" | "pptx"
        | "odp" => IconKind::Document,
        "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "cpp" | "h" | "hpp" | "go" | "java"
        | "kt" | "sh" | "bash" | "zsh" | "toml" | "json" | "yaml" | "yml" | "xml" | "html"
        | "css" | "scss" | "md" | "txt" | "sql" | "lua" => IconKind::Code,
        "zip" | "tar" | "gz" | "tgz" | "xz" | "bz2" | "zst" | "7z" | "rar" | "deb" | "rpm"
        | "appimage" => IconKind::Archive,
        _ => IconKind::GenericFile,
    }
}

pub fn file_icon(kind: IconKind, alpha: f32) -> Svg<'static> {
    let bytes: &'static [u8] = match kind {
        IconKind::GenericFile => GENERIC_FILE_SVG,
        IconKind::Image => IMAGE_SVG,
        IconKind::Video => VIDEO_SVG,
        IconKind::Audio => AUDIO_SVG,
        IconKind::Folder => FOLDER_SVG,
        IconKind::Document => DOCUMENT_SVG,
        IconKind::Code => CODE_SVG,
        IconKind::Archive => ARCHIVE_SVG,
        IconKind::App => APP_SVG,
        IconKind::TerminalApp => TERMINAL_SVG,
    };

    svg(svg::Handle::from_memory(bytes))
        .width(Length::Fixed(24.0))
        .height(Length::Fixed(24.0))
        .opacity(alpha)
}

pub fn search_icon(alpha: f32) -> Svg<'static> {
    svg(svg::Handle::from_memory(SEARCH_SVG))
        .width(Length::Fixed(18.0))
        .height(Length::Fixed(18.0))
        .opacity(alpha)
        .style(move |_theme, _status| svg::Style {
            color: Some(Color::from_rgba(0.522, 0.522, 0.545, alpha)),
        })
}

pub fn calculator_icon(alpha: f32) -> Svg<'static> {
    svg(svg::Handle::from_memory(CALCULATOR_SVG))
        .width(Length::Fixed(24.0))
        .height(Length::Fixed(24.0))
        .opacity(alpha)
}

pub fn copy_icon(alpha: f32) -> Svg<'static> {
    svg(svg::Handle::from_memory(COPY_SVG))
        .width(Length::Fixed(16.0))
        .height(Length::Fixed(16.0))
        .opacity(alpha)
        .style(move |_theme, _status| svg::Style {
            color: Some(Color::from_rgba(0.82, 0.82, 0.85, alpha)),
        })
}

const CALCULATOR_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
  <rect x="3" y="2" width="18" height="20" rx="4" fill="#2A2A2D" stroke="#525258" stroke-width="1.2"/>
  <rect x="5.8" y="4.8" width="12.4" height="4.4" rx="1.2" fill="#E5E7EB"/>
  <circle cx="7.6" cy="12.6" r="1.35" fill="#9CA3AF"/>
  <circle cx="12" cy="12.6" r="1.35" fill="#9CA3AF"/>
  <circle cx="7.6" cy="16.4" r="1.35" fill="#9CA3AF"/>
  <circle cx="12" cy="16.4" r="1.35" fill="#9CA3AF"/>
  <rect x="14.9" y="11.2" width="3.2" height="6.6" rx="1.2" fill="#F59E0B"/>
</svg>"##;

const COPY_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
  <rect x="9" y="9" width="11" height="11" rx="2"/>
  <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/>
</svg>"##;

const SEARCH_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
  <circle cx="11" cy="11" r="7"/>
  <path d="M20 20l-4.2-4.2"/>
</svg>"##;

// Default white paper with folded top-right corner
const GENERIC_FILE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
  <path d="M6 2.5h8.2L19 7.3V20a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 5 20V4a1.5 1.5 0 0 1 1.5-1.5z" fill="#F2F4F8" stroke="#CBD2DF" stroke-width="0.9"/>
  <path d="M14.2 2.5V6a1.3 1.3 0 0 0 1.3 1.3H19z" fill="#CFD6E3"/>
</svg>"##;

const IMAGE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
  <rect x="2.5" y="4" width="19" height="16" rx="3" fill="#1E3A3A" stroke="#34D399" stroke-width="1.2"/>
  <circle cx="8.2" cy="9.2" r="1.9" fill="#FDE68A"/>
  <path d="M4.2 17.8l4.7-5 3.3 3.2 2.8-2.8 4.8 4.6z" fill="#34D399"/>
</svg>"##;

const VIDEO_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
  <rect x="2.5" y="4" width="19" height="16" rx="3" fill="#2B2447" stroke="#A78BFA" stroke-width="1.2"/>
  <path d="M10 8.5l6.2 3.5-6.2 3.5z" fill="#DDD6FE"/>
</svg>"##;

const AUDIO_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
  <rect x="2.5" y="3" width="19" height="18" rx="4" fill="#3E2034" stroke="#F472B6" stroke-width="1.2"/>
  <path d="M10.5 15.8V8.4l6.2-1.4v7.4" fill="none" stroke="#FBCFE8" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>
  <circle cx="8.6" cy="16.2" r="2.1" fill="#F472B6"/>
  <circle cx="14.8" cy="14.8" r="2.1" fill="#F472B6"/>
</svg>"##;

const FOLDER_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
  <path d="M3 6.5A2 2 0 0 1 5 4.5h4.3l1.9 2.2H19a2 2 0 0 1 2 2v9.3a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" fill="#5BA4F5"/>
  <path d="M3 9.2h18v8.8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" fill="#7AB8FF"/>
</svg>"##;

const DOCUMENT_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
  <path d="M6 2.5h8.2L19 7.3V20a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 5 20V4a1.5 1.5 0 0 1 1.5-1.5z" fill="#F4F6FA" stroke="#E17C7C" stroke-width="1"/>
  <path d="M14.2 2.5V6a1.3 1.3 0 0 0 1.3 1.3H19z" fill="#F2B8B8"/>
  <rect x="7.8" y="10.2" width="8.4" height="1.4" rx="0.7" fill="#D9534F"/>
  <rect x="7.8" y="13.2" width="8.4" height="1.3" rx="0.65" fill="#9AA5B8"/>
  <rect x="7.8" y="16" width="5.8" height="1.3" rx="0.65" fill="#9AA5B8"/>
</svg>"##;

const CODE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
  <path d="M6 2.5h8.2L19 7.3V20a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 5 20V4a1.5 1.5 0 0 1 1.5-1.5z" fill="#1D2A3A" stroke="#60A5FA" stroke-width="1.1"/>
  <path d="M14.2 2.5V6a1.3 1.3 0 0 0 1.3 1.3H19z" fill="#3B82F6"/>
  <path d="M9.6 11.4L7.4 13.8l2.2 2.4M14.4 11.4l2.2 2.4-2.2 2.4M12.7 10.6l-1.4 6.4" fill="none" stroke="#93C5FD" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>
</svg>"##;

const ARCHIVE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
  <rect x="3" y="4" width="18" height="16" rx="2.8" fill="#3B2E1E" stroke="#FBBF24" stroke-width="1.2"/>
  <rect x="10.8" y="4" width="2.4" height="16" fill="#F59E0B" fill-opacity="0.55"/>
  <rect x="9.6" y="8.2" width="4.8" height="2.4" rx="0.8" fill="#FDE68A"/>
</svg>"##;

const APP_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
  <rect x="2.5" y="2.5" width="19" height="19" rx="5" fill="#2F59D1"/>
  <rect x="6.5" y="6.5" width="4.8" height="4.8" rx="1.4" fill="#FFFFFF"/>
  <rect x="12.7" y="6.5" width="4.8" height="4.8" rx="1.4" fill="#BFD7FF"/>
  <rect x="6.5" y="12.7" width="4.8" height="4.8" rx="1.4" fill="#BFD7FF"/>
  <rect x="12.7" y="12.7" width="4.8" height="4.8" rx="1.4" fill="#FFFFFF"/>
</svg>"##;

const TERMINAL_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
  <rect x="2.5" y="3.5" width="19" height="17" rx="4" fill="#181C22" stroke="#6E7B91" stroke-width="1.2"/>
  <path d="M6.8 9.2l3.4 2.8-3.4 2.8" fill="none" stroke="#4ADE80" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>
  <line x1="12.2" y1="15.2" x2="17" y2="15.2" stroke="#E5E7EB" stroke-width="1.9" stroke-linecap="round"/>
</svg>"##;
