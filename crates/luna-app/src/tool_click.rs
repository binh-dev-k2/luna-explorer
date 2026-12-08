//! Click dispatch for Extensions tool modals.

use super::*;

pub(super) enum ToolClick {
    Rename(RenameHit),
    Extract(ExtractHit),
    ImgConv(ImgConvHit),
    Dup(DupHit),
    Hub(HubHit),
}

impl App {
    pub(super) fn dispatch_tool_click(&mut self, click: ToolClick) -> Result<()> {
        match click {
            ToolClick::Rename(RenameHit::Close | RenameHit::Cancel)
            | ToolClick::Extract(ExtractHit::Close | ExtractHit::Cancel)
            | ToolClick::ImgConv(ImgConvHit::Close | ImgConvHit::Cancel)
            | ToolClick::Dup(DupHit::Close)
            | ToolClick::Hub(HubHit::Close) => self.view2.active_tool = None,
            ToolClick::Rename(RenameHit::Field(i)) => {
                if let Some(ActiveTool::Rename(st)) = self.view2.active_tool.as_mut() {
                    st.focused = i;
                }
            }
            ToolClick::Rename(RenameHit::Format) => {
                if let Some(ActiveTool::Rename(st)) = self.view2.active_tool.as_mut() {
                    st.rule.format = st.rule.format.next();
                    st.sync_preview();
                }
            }
            ToolClick::Rename(RenameHit::AutoNum) => {
                if let Some(ActiveTool::Rename(st)) = self.view2.active_tool.as_mut() {
                    st.rule.auto_number = !st.rule.auto_number;
                    st.sync_preview();
                }
            }
            ToolClick::Rename(RenameHit::Reset) => {
                if let Some(ActiveTool::Rename(st)) = self.view2.active_tool.as_mut() {
                    st.reset();
                }
            }
            ToolClick::Rename(RenameHit::GetSelected) => {
                let items = self.gather_tool_items(&[], None);
                if let Some(ActiveTool::Rename(st)) = self.view2.active_tool.as_mut() {
                    st.set_items(items);
                }
            }
            ToolClick::Rename(RenameHit::Apply) => self.run_batch_rename(),
            ToolClick::Extract(ExtractHit::Mode(m)) => {
                if let Some(ActiveTool::Extract(st)) = self.view2.active_tool.as_mut() {
                    st.cfg.mode = m;
                }
            }
            ToolClick::Extract(ExtractHit::Field(i)) => {
                if let Some(ActiveTool::Extract(st)) = self.view2.active_tool.as_mut() {
                    st.focused = i;
                }
            }
            ToolClick::Extract(ExtractHit::ToggleOpenOut) => {
                if let Some(ActiveTool::Extract(st)) = self.view2.active_tool.as_mut() {
                    st.cfg.open_output = !st.cfg.open_output;
                }
            }
            ToolClick::Extract(ExtractHit::ToggleRecycle) => {
                if let Some(ActiveTool::Extract(st)) = self.view2.active_tool.as_mut() {
                    st.cfg.recycle_archive = !st.cfg.recycle_archive;
                }
            }
            ToolClick::Extract(ExtractHit::GetSelected) => {
                let archs: Vec<String> = self
                    .gather_tool_items(&[], Some(&["zip", "7z", "rar", "tar", "gz", "tgz"]))
                    .into_iter()
                    .map(|(p, _)| p)
                    .collect();
                if let Some(ActiveTool::Extract(st)) = self.view2.active_tool.as_mut() {
                    st.archives = archs;
                    st.scroll = 0.0;
                }
            }
            ToolClick::Extract(ExtractHit::Apply) => self.run_smart_extract(),
            ToolClick::ImgConv(ImgConvHit::Format(f)) => {
                if let Some(ActiveTool::ImgConv(st)) = self.view2.active_tool.as_mut() {
                    st.opt.format = f;
                }
            }
            ToolClick::ImgConv(ImgConvHit::Quality(q)) => {
                if let Some(ActiveTool::ImgConv(st)) = self.view2.active_tool.as_mut() {
                    st.opt.quality = q;
                }
            }
            ToolClick::ImgConv(ImgConvHit::MaxEdge(e)) => {
                if let Some(ActiveTool::ImgConv(st)) = self.view2.active_tool.as_mut() {
                    st.opt.max_edge = e;
                }
            }
            ToolClick::ImgConv(ImgConvHit::OutDir) => {}
            ToolClick::ImgConv(ImgConvHit::GetSelected) => {
                let imgs = self.gather_images(&[]);
                if let Some(ActiveTool::ImgConv(st)) = self.view2.active_tool.as_mut() {
                    st.files = imgs;
                    st.scroll = 0.0;
                }
            }
            ToolClick::ImgConv(ImgConvHit::Apply) => self.run_img_convert(),
            ToolClick::Dup(DupHit::ToggleContent) => {
                if let Some(ActiveTool::Dup(st)) = self.view2.active_tool.as_mut() {
                    st.crit.match_content = !st.crit.match_content;
                }
            }
            ToolClick::Dup(DupHit::ToggleName) => {
                if let Some(ActiveTool::Dup(st)) = self.view2.active_tool.as_mut() {
                    st.crit.match_name = !st.crit.match_name;
                }
            }
            ToolClick::Dup(DupHit::ToggleSize) => {
                if let Some(ActiveTool::Dup(st)) = self.view2.active_tool.as_mut() {
                    st.crit.match_size = !st.crit.match_size;
                }
            }
            ToolClick::Dup(DupHit::MinKb) => {}
            ToolClick::Dup(DupHit::ScanOrStop) => self.start_or_stop_dup_scan(),
            ToolClick::Dup(DupHit::ToggleFile(gi, fi)) => {
                if let Some(ActiveTool::Dup(st)) = self.view2.active_tool.as_mut() {
                    if let Some(f) = st.groups.get_mut(gi).and_then(|g| g.files.get_mut(fi)) {
                        f.checked = !f.checked;
                    }
                }
            }
            ToolClick::Dup(DupHit::SelectCopies) => {
                if let Some(ActiveTool::Dup(st)) = self.view2.active_tool.as_mut() {
                    st.select_all_copies();
                }
            }
            ToolClick::Dup(DupHit::DeleteSelected) => self.delete_dup_selected(),
            ToolClick::Hub(HubHit::Toggle(id)) => {
                self.view2.ext.toggle(id);
                self.view2.ext.save_default();
            }
            ToolClick::Hub(HubHit::Open(id)) => {
                self.view2.active_tool = None;
                return self.open_ext_tool(id.code(), &[]);
            }
        }
        Ok(())
    }
}
