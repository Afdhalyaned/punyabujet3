//! Turns PDF pages into words with positions. Every PDF reader builds on this file.

use model::ReadError;
use pdfium_render::prelude::*;
use std::path::Path;

/// Gap between two letters, in points, that still counts as one word.
const LETTER_GAP: f32 = 1.5;
/// Vertical distance for letters of one line in the normal reading.
const NORMAL_LINE_GAP: f32 = 3.0;
/// Vertical distance for layouts that print their rows close together.
const TIGHT_LINE_GAP: f32 = 2.0;
/// Smallest and largest font size taken seriously. Some PDFs report broken sizes.
const FONT_SIZE_RANGE: (f32, f32) = (4.0, 40.0);

/// A piece of text with its position. The origin is the top left of the page.
#[derive(Clone, Debug)]
pub struct Word {
    /// The text.
    pub text: String,
    /// Left edge.
    pub left: f32,
    /// Right edge.
    pub right: f32,
    /// Upper edge.
    pub top: f32,
    /// Lower edge.
    pub bottom: f32,
}

/// One page, reduced to its letters.
#[derive(Clone, Debug, Default)]
pub struct Page {
    /// Every visible letter.
    letters: Vec<Word>,
}

impl Page {
    /// Returns the words, letters grouped with the normal line distance. (FSD 3.2, `extract_words`)
    pub fn words(&self) -> Vec<Word> {
        build_lines(&self.letters, NORMAL_LINE_GAP).into_iter().flatten().collect()
    }

    /// Returns the words of layouts with tightly printed rows.
    pub fn tight_words(&self) -> Vec<Word> {
        build_lines(&self.letters, TIGHT_LINE_GAP).into_iter().flatten().collect()
    }

    /// Returns the page as plain lines of text.
    pub fn text(&self) -> String {
        build_lines(&self.letters, NORMAL_LINE_GAP).iter().map(|line| join_words(line)).collect::<Vec<_>>().join("\n")
    }
}

/// An opened PDF.
#[derive(Clone, Debug)]
pub struct PdfContent {
    /// Pages in order.
    pub pages: Vec<Page>,
    /// Creation time as stored in the file, for example `D:20261225...`. Empty when missing.
    pub created_at: String,
    /// Password that opened it, or empty.
    pub password: String,
}

/// The PDF engine. Loading it is slow, so the app keeps one for its whole life.
pub struct PdfEngine {
    /// Bindings to the PDFium library.
    pdfium: Pdfium,
}

impl PdfEngine {
    /// Loads the PDFium library from a file.
    ///
    /// # Errors
    /// Returns the technical reason when the library is missing or has another version.
    pub fn load(library: &Path) -> Result<PdfEngine, String> {
        let bindings = Pdfium::bind_to_library(library).map_err(|error| format!("{error:?}"))?;
        Ok(PdfEngine { pdfium: Pdfium::new(bindings) })
    }

    /// Opens a PDF and reads the letters of all pages. (FSD 3.2, `open_document`)
    ///
    /// Rules: tried without a password first, then with each known one.
    ///
    /// # Errors
    /// `Locked` when no password fits, `Damaged` when it is not a working PDF, and `NoText`
    /// when it only holds pictures.
    pub fn open(&self, content: &[u8], passwords: &[String]) -> Result<PdfContent, ReadError> {
        let attempts = std::iter::once(None).chain(passwords.iter().map(|password| Some(password.as_str())));
        let mut opened = None;
        for password in attempts {
            match self.pdfium.load_pdf_from_byte_slice(content, password) {
                Ok(document) => {
                    opened = Some((document, password.unwrap_or_default().to_string()));
                    break;
                }
                Err(PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError)) => {}
                Err(_) => return Err(ReadError::Damaged),
            }
        }
        let (document, password) = opened.ok_or(ReadError::Locked)?;
        let pages = document.pages().iter().map(|page| read_page(&page)).collect::<Result<Vec<_>, _>>().map_err(|_| ReadError::Damaged)?;
        if pages.iter().all(|page| page.letters.is_empty()) {
            return Err(ReadError::NoText);
        }
        let created_at = document.metadata().get(PdfDocumentMetadataTagType::CreationDate).map(|tag| tag.value().to_string()).unwrap_or_default();
        Ok(PdfContent { pages, created_at, password })
    }
}

/// Reads every letter of a page.
///
/// Rules: the baseline decides the line, not the height of the letter, because some banks mix
/// fonts whose heights differ. Letters that PDFium adds by itself are left out.
fn read_page(page: &PdfPage<'_>) -> Result<Page, PdfiumError> {
    let height = page.height().value;
    let text = page.text()?;
    let mut letters = Vec::new();
    for letter in text.chars().iter() {
        if letter.is_generated().unwrap_or(false) {
            continue;
        }
        let (Some(content), Ok(bounds), Ok(baseline)) = (letter.unicode_string(), letter.loose_bounds(), letter.origin_y()) else { continue };
        let bottom = height - baseline.value;
        let size = letter.scaled_font_size().value.abs().clamp(FONT_SIZE_RANGE.0, FONT_SIZE_RANGE.1);
        letters.push(Word { text: repair_letter(&content), left: bounds.left().value, right: bounds.right().value, top: bottom - size, bottom });
    }
    Ok(Page { letters })
}

/// Repairs letters whose code in the font table is wrong.
///
/// Why: one bank font joins "ft" in one sign with the code of another letter, and long words
/// that wrap carry an invisible hyphen.
fn repair_letter(content: &str) -> String {
    match content {
        "\u{1e3}" => "ft".to_string(),
        "\u{2}" => "-".to_string(),
        other => other.to_string(),
    }
}

/// Groups letters into lines and words.
///
/// Rules: a letter joins the line above when its top is within `line_gap` of the letter before.
/// Inside a line, letters closer than [`LETTER_GAP`] form a word, and a space always ends it.
fn build_lines(letters: &[Word], line_gap: f32) -> Vec<Vec<Word>> {
    let mut sorted = letters.to_vec();
    sorted.sort_by(|a, b| a.top.total_cmp(&b.top));
    let mut lines: Vec<Vec<Word>> = Vec::new();
    let mut last_top = f32::NEG_INFINITY;
    for letter in sorted {
        let top = letter.top;
        match lines.last_mut() {
            Some(line) if top <= last_top + line_gap => line.push(letter),
            _ => lines.push(vec![letter]),
        }
        last_top = top;
    }
    lines.into_iter().map(build_words).filter(|line| !line.is_empty()).collect()
}

/// Joins the letters of one line into words.
fn build_words(mut letters: Vec<Word>) -> Vec<Word> {
    letters.sort_by(|a, b| a.left.total_cmp(&b.left));
    let mut words: Vec<Word> = Vec::new();
    let mut is_open = false;
    for letter in letters {
        if letter.text.trim().is_empty() {
            is_open = false;
            continue;
        }
        match words.last_mut() {
            Some(word) if is_open && letter.left <= word.right + LETTER_GAP => {
                word.text.push_str(&letter.text);
                word.right = word.right.max(letter.right);
                word.top = word.top.min(letter.top);
                word.bottom = word.bottom.max(letter.bottom);
            }
            _ => words.push(letter),
        }
        is_open = true;
    }
    words
}

/// Groups words into rows. (FSD 3.2, `group_rows`)
///
/// Rules: a word joins the row when its top is closer than `gap` to the row's first word.
/// Rows run from top to bottom and words from left to right.
pub fn group_rows(mut words: Vec<Word>, gap: f32) -> Vec<Vec<Word>> {
    words.sort_by(|a, b| a.top.total_cmp(&b.top).then(a.left.total_cmp(&b.left)));
    let mut rows: Vec<Vec<Word>> = Vec::new();
    for word in words {
        match rows.last_mut() {
            Some(row) if (row[0].top - word.top).abs() < gap => row.push(word),
            _ => rows.push(vec![word]),
        }
    }
    for row in &mut rows {
        row.sort_by(|a, b| a.left.total_cmp(&b.left));
    }
    rows
}

/// Joins words with single spaces.
pub fn join_words(words: &[Word]) -> String {
    words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" ")
}
