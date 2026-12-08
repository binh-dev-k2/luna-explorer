use super::*;

#[test]
fn parses_headings_styles_code_lists_tables_and_blocks_remote_images() {
    let md = "\
# Main
Hi **bold** *it* ~~del~~ `code` [site](https://example.com)

> quoted

---

- [x] task one
    1. nested one

| A | B |
|---|---|
| 1 | 2 |

```rs
let x = 1;
```

![pic](https://evil.test/x.png)
";
    let doc = parse_markdown(md, r"D:\tmp\note.md", false, md.len() as u64);
    assert!(matches!(doc.blocks[0], MdBlock::Heading { level: 1, .. }));
    assert!(doc.blocks.iter().any(|b| matches!(b, MdBlock::Rule)));
    assert!(doc
        .blocks
        .iter()
        .any(|b| matches!(b, MdBlock::BlockQuote(_))));
    assert!(doc.blocks.iter().any(|b| matches!(
        b,
        MdBlock::ListItem {
            marker: ListMarker::Task(true),
            ..
        }
    )));
    assert!(doc.blocks.iter().any(|b| matches!(
        b,
        MdBlock::ListItem {
            depth: 1,
            marker: ListMarker::Ordered(1),
            ..
        }
    )));
    assert!(doc
        .blocks
        .iter()
        .any(|b| matches!(b, MdBlock::Table { .. })));
    assert!(doc
        .blocks
        .iter()
        .any(|b| matches!(b, MdBlock::CodeBlock { lang, .. } if lang == "rs")));
    assert!(doc.blocks.iter().any(|b| matches!(
        b,
        MdBlock::Image {
            local_path: None,
            remote_blocked: true,
            ..
        }
    )));
}
