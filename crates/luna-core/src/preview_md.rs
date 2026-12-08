//! Rich Markdown parser built on `pulldown-cmark` with size caps and safe local image paths.

use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use pulldown_cmark::{BlockQuoteKind, Event, Options, Parser, Tag, TagEnd};

/// Maximum Markdown bytes parsed per preview to prevent UI/worker stalls on huge files.
pub const MAX_MARKDOWN_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MdRun {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListMarker {
    Bullet,
    Ordered(u64),
    Task(bool),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MdBlock {
    Heading {
        level: u8,
        runs: Vec<MdRun>,
    },
    Paragraph(Vec<MdRun>),
    CodeBlock {
        lang: String,
        code: String,
    },
    ListItem {
        depth: u16,
        marker: ListMarker,
        runs: Vec<MdRun>,
    },
    BlockQuote(Vec<MdRun>),
    Rule,
    Table {
        header: Vec<Vec<MdRun>>,
        rows: Vec<Vec<Vec<MdRun>>>,
    },
    Image {
        alt: String,
        local_path: Option<PathBuf>,
        remote_blocked: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkdownDoc {
    pub blocks: Vec<MdBlock>,
    pub partial: bool,
    pub total_bytes: u64,
}

/// Resolves relative local image references safely inside `md_path`'s directory; blocks all network URLs.
pub fn resolve_local_image(md_path: &str, url: &str) -> (Option<PathBuf>, bool) {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return (None, false);
    }
    let lower = trimmed.to_ascii_lowercase();
    if ["http://", "https://", "ftp://", "data:", "//"]
        .iter()
        .any(|p| lower.starts_with(p))
        || trimmed.starts_with('\\')
    {
        return (None, true);
    }
    let rel = Path::new(trimmed);
    if rel.is_absolute()
        || rel
            .components()
            .any(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
    {
        return (None, false);
    }
    let Some(base) = Path::new(md_path).parent() else {
        return (None, false);
    };
    let joined = base.join(rel);
    if let (Ok(canon_base), Ok(canon_img)) = (base.canonicalize(), joined.canonicalize()) {
        if canon_img.starts_with(&canon_base) && canon_img.is_file() {
            return (Some(canon_img), false);
        }
    }
    (None, false)
}

/// Loads and parses a Markdown file up to `MAX_MARKDOWN_BYTES`.
pub fn load_markdown_file(path: &str) -> Option<MarkdownDoc> {
    let file = File::open(path).ok()?;
    let total_bytes = file.metadata().ok()?.len();
    let partial = total_bytes > MAX_MARKDOWN_BYTES;
    let take = total_bytes.min(MAX_MARKDOWN_BYTES) as usize;
    let mut buf = Vec::with_capacity(take);
    file.take(MAX_MARKDOWN_BYTES).read_to_end(&mut buf).ok()?;
    if buf.contains(&0) {
        return None;
    }
    let text = String::from_utf8_lossy(&buf);
    Some(parse_markdown(&text, path, partial, total_bytes))
}

#[derive(Default)]
struct RunStyle {
    bold: bool,
    italic: bool,
    strike: bool,
    link: Option<String>,
}

impl RunStyle {
    fn push_text(&self, runs: &mut Vec<MdRun>, text: &str, code: bool) {
        if text.is_empty() {
            return;
        }
        if let Some(last) = runs.last_mut() {
            if last.bold == self.bold
                && last.italic == self.italic
                && last.strike == self.strike
                && last.code == code
                && last.link == self.link
            {
                last.text.push_str(text);
                return;
            }
        }
        runs.push(MdRun {
            text: text.to_owned(),
            bold: self.bold,
            italic: self.italic,
            strike: self.strike,
            code,
            link: self.link.clone(),
        });
    }
}

enum ActiveBlock {
    Heading(u8),
    Paragraph,
    Code(String),
    ListItem(u16, ListMarker),
    Quote,
}

/// Parses CommonMark + GFM tables/strikethrough/tasklists into styled blocks.
pub fn parse_markdown(src: &str, md_path: &str, partial: bool, total_bytes: u64) -> MarkdownDoc {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let parser = Parser::new_ext(src, opts);
    let mut blocks = Vec::new();
    let mut runs = Vec::new();
    let mut style = RunStyle::default();
    let mut active: Option<ActiveBlock> = None;
    let mut list_stack: Vec<Option<u64>> = Vec::new();
    let mut in_quote = false;
    let mut quote_prefix: Option<&'static str> = None;
    let mut table_head: Vec<Vec<MdRun>> = Vec::new();
    let mut table_rows: Vec<Vec<Vec<MdRun>>> = Vec::new();
    let mut cur_row: Vec<Vec<MdRun>> = Vec::new();
    let mut in_table = false;
    let mut in_thead = false;
    let mut in_cell = false;
    let mut img_url: Option<(String, String)> = None;
    let mut code_buf = String::new();
    let mut next_task: Option<bool> = None;

    let flush_inline = |act: &mut Option<ActiveBlock>,
                        r: &mut Vec<MdRun>,
                        task: &mut Option<bool>,
                        out: &mut Vec<MdBlock>| {
        let taken = std::mem::take(r);
        match act.take() {
            Some(ActiveBlock::Heading(level)) if !taken.is_empty() => {
                out.push(MdBlock::Heading { level, runs: taken });
            }
            Some(ActiveBlock::Paragraph) if !taken.is_empty() => {
                out.push(MdBlock::Paragraph(taken))
            }
            Some(ActiveBlock::ListItem(depth, mut marker)) if !taken.is_empty() => {
                if let Some(done) = task.take() {
                    marker = ListMarker::Task(done);
                }
                out.push(MdBlock::ListItem {
                    depth,
                    marker,
                    runs: taken,
                });
            }
            Some(ActiveBlock::Quote) if !taken.is_empty() => out.push(MdBlock::BlockQuote(taken)),
            _ => {}
        }
    };

    for ev in parser {
        match ev {
            Event::Start(tag) => match tag {
                Tag::Heading { level, .. } => {
                    flush_inline(&mut active, &mut runs, &mut next_task, &mut blocks);
                    active = Some(ActiveBlock::Heading(level as u8));
                }
                Tag::Paragraph => {
                    if !in_table && active.is_none() {
                        active = Some(if in_quote {
                            if let Some(p) = quote_prefix.take() {
                                style.bold = true;
                                style.push_text(&mut runs, p, false);
                                style.bold = false;
                            }
                            ActiveBlock::Quote
                        } else {
                            ActiveBlock::Paragraph
                        });
                    }
                }
                Tag::BlockQuote(kind) => {
                    in_quote = true;
                    quote_prefix = kind.map(|k| match k {
                        BlockQuoteKind::Note => "Note: ",
                        BlockQuoteKind::Tip => "Tip: ",
                        BlockQuoteKind::Important => "Important: ",
                        BlockQuoteKind::Warning => "Warning: ",
                        BlockQuoteKind::Caution => "Caution: ",
                    });
                }
                Tag::CodeBlock(kind) => {
                    flush_inline(&mut active, &mut runs, &mut next_task, &mut blocks);
                    let lang = match kind {
                        pulldown_cmark::CodeBlockKind::Fenced(l) => l.trim().to_owned(),
                        pulldown_cmark::CodeBlockKind::Indented => String::new(),
                    };
                    code_buf.clear();
                    active = Some(ActiveBlock::Code(lang));
                }
                Tag::List(start) => {
                    flush_inline(&mut active, &mut runs, &mut next_task, &mut blocks);
                    list_stack.push(start);
                }
                Tag::Item => {
                    flush_inline(&mut active, &mut runs, &mut next_task, &mut blocks);
                    let depth = list_stack.len().saturating_sub(1) as u16;
                    let marker = match list_stack.last_mut() {
                        Some(Some(n)) => {
                            let cur = *n;
                            *n += 1;
                            ListMarker::Ordered(cur)
                        }
                        _ => ListMarker::Bullet,
                    };
                    active = Some(ActiveBlock::ListItem(depth, marker));
                }
                Tag::Table(_) => {
                    flush_inline(&mut active, &mut runs, &mut next_task, &mut blocks);
                    in_table = true;
                    table_head.clear();
                    table_rows.clear();
                }
                Tag::TableHead => {
                    in_thead = true;
                    cur_row.clear();
                }
                Tag::TableRow => cur_row.clear(),
                Tag::TableCell => {
                    in_cell = true;
                    runs.clear();
                }
                Tag::Emphasis => style.italic = true,
                Tag::Strong => style.bold = true,
                Tag::Strikethrough => style.strike = true,
                Tag::Link { dest_url, .. } => style.link = Some(dest_url.into_string()),
                Tag::Image { dest_url, .. } => {
                    img_url = Some((dest_url.into_string(), String::new()));
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Heading(_) => {
                    flush_inline(&mut active, &mut runs, &mut next_task, &mut blocks)
                }
                TagEnd::Paragraph => {
                    if !matches!(active, Some(ActiveBlock::ListItem(..))) {
                        flush_inline(&mut active, &mut runs, &mut next_task, &mut blocks);
                    }
                }
                TagEnd::BlockQuote(_) => {
                    flush_inline(&mut active, &mut runs, &mut next_task, &mut blocks);
                    in_quote = false;
                }
                TagEnd::CodeBlock => {
                    if let Some(ActiveBlock::Code(lang)) = active.take() {
                        blocks.push(MdBlock::CodeBlock {
                            lang,
                            code: std::mem::take(&mut code_buf).trim_end().to_owned(),
                        });
                    }
                }
                TagEnd::List(_) => {
                    flush_inline(&mut active, &mut runs, &mut next_task, &mut blocks);
                    list_stack.pop();
                }
                TagEnd::Item => flush_inline(&mut active, &mut runs, &mut next_task, &mut blocks),
                TagEnd::TableCell => {
                    in_cell = false;
                    cur_row.push(std::mem::take(&mut runs));
                }
                TagEnd::TableHead => {
                    in_thead = false;
                    table_head = std::mem::take(&mut cur_row);
                }
                TagEnd::TableRow => {
                    if !in_thead {
                        table_rows.push(std::mem::take(&mut cur_row));
                    }
                }
                TagEnd::Table => {
                    in_table = false;
                    blocks.push(MdBlock::Table {
                        header: std::mem::take(&mut table_head),
                        rows: std::mem::take(&mut table_rows),
                    });
                }
                TagEnd::Emphasis => style.italic = false,
                TagEnd::Strong => style.bold = false,
                TagEnd::Strikethrough => style.strike = false,
                TagEnd::Link => style.link = None,
                TagEnd::Image => {
                    if let Some((url, alt)) = img_url.take() {
                        let (local_path, remote_blocked) = resolve_local_image(md_path, &url);
                        blocks.push(MdBlock::Image {
                            alt,
                            local_path,
                            remote_blocked,
                        });
                    }
                }
                _ => {}
            },
            Event::Text(t) => {
                if let Some((_, ref mut alt)) = img_url {
                    alt.push_str(&t);
                } else if matches!(active, Some(ActiveBlock::Code(_))) {
                    code_buf.push_str(&t);
                } else if in_cell || active.is_some() {
                    style.push_text(&mut runs, &t, false);
                }
            }
            Event::Code(t) => {
                if in_cell || active.is_some() {
                    style.push_text(&mut runs, &t, true);
                }
            }
            Event::SoftBreak => {
                if in_cell || active.is_some() {
                    style.push_text(&mut runs, " ", false);
                }
            }
            Event::HardBreak => {
                if in_cell || active.is_some() {
                    style.push_text(&mut runs, "\n", false);
                }
            }
            Event::Rule => {
                flush_inline(&mut active, &mut runs, &mut next_task, &mut blocks);
                blocks.push(MdBlock::Rule);
            }
            Event::TaskListMarker(done) => next_task = Some(done),
            Event::Html(_)
            | Event::InlineHtml(_)
            | Event::FootnoteReference(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_) => {}
        }
    }
    flush_inline(&mut active, &mut runs, &mut next_task, &mut blocks);
    MarkdownDoc {
        blocks,
        partial,
        total_bytes,
    }
}

#[cfg(test)]
#[path = "preview_md_tests.rs"]
mod tests;
