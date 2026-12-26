use er_core::browser_annotations::{AssetId, BrowserAnnotation};
use er_core::browser_prompt::{
    render_browser_annotations, render_load_error, BrowserPromptOpts, ImageDelivery,
};
use serde_json::json;

use super::pr_resolve::ResolvedPrRef;

pub const MAX_IMAGE_BYTES: usize = 16 * 1024 * 1024;
pub const SIZE_LIMIT: &str = "response size limit";
pub const IMAGES_OFF: &str = "include_images=false";
pub const NO_ANNOTATIONS: &str = "# Browser comments:\n\nNo browser annotations.\n";
const MISSING: &str = "the screenshot file is missing";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Text(String),
    Png(Vec<u8>),
}

pub fn png_base64(bytes: &[u8]) -> String {
    crate::browser_annotations::base64_encode(bytes)
}

pub fn browser_annotations(pr: &ResolvedPrRef, include_images: bool) -> Result<Vec<Block>, String> {
    let er_dir = pr.bucket_path.as_str();
    let hide = |text: &str| without_paths(text, er_dir);
    let rows = crate::browser_annotations::stored_rows(er_dir)
        .map_err(|reason| render_load_error(&hide(&reason)))?;
    let images = include_images.then_some(MAX_IMAGE_BYTES);
    let mut blocks = blocks_of(&rows, images, |id| {
        crate::browser_annotations::read_png(er_dir, id)
    })?;
    for block in &mut blocks {
        if let Block::Text(text) = block {
            *text = hide(text);
        }
    }
    Ok(blocks)
}

fn blocks_of(
    rows: &[BrowserAnnotation],
    images: Option<usize>,
    mut read: impl FnMut(&AssetId) -> Result<Option<Vec<u8>>, String>,
) -> Result<Vec<Block>, String> {
    let mut opts = BrowserPromptOpts::default();
    let mut pngs = std::collections::BTreeMap::new();
    let mut left = images.unwrap_or(0);
    let mut spent = false;
    for asset_id in rows.iter().filter_map(|row| row.image.asset_id()) {
        let delivery = if images.is_none() {
            ImageDelivery::Omitted {
                reason: IMAGES_OFF.to_string(),
            }
        } else if spent {
            ImageDelivery::Omitted {
                reason: SIZE_LIMIT.to_string(),
            }
        } else {
            match read(asset_id) {
                Ok(Some(bytes)) if wire_size(&bytes) <= left => {
                    left -= wire_size(&bytes);
                    pngs.insert(asset_id.clone(), bytes);
                    ImageDelivery::Included
                }
                Ok(Some(_)) => {
                    spent = true;
                    ImageDelivery::Omitted {
                        reason: SIZE_LIMIT.to_string(),
                    }
                }
                Ok(None) => ImageDelivery::Unavailable {
                    reason: MISSING.to_string(),
                },
                Err(reason) => ImageDelivery::Unavailable { reason },
            }
        };
        opts.image_delivery.insert(asset_id.clone(), delivery);
    }
    let prompt = render_browser_annotations(rows, &opts);
    let text = if prompt.text.is_empty() {
        NO_ANNOTATIONS.to_string()
    } else {
        prompt.text
    };
    let mut blocks = vec![Block::Text(text)];
    for image in prompt.images {
        match opts.image_delivery.get(&image.asset_id) {
            Some(ImageDelivery::Included) => {
                if let Some(bytes) = pngs.remove(&image.asset_id) {
                    blocks.push(Block::Text(image.caption));
                    blocks.push(Block::Png(bytes));
                }
            }
            Some(ImageDelivery::Omitted { reason }) if reason == SIZE_LIMIT => {
                blocks.push(Block::Text(image.caption));
                blocks.push(Block::Text(format!("image omitted: {SIZE_LIMIT}")));
            }
            _ => {}
        }
    }
    let records = serde_json::to_string_pretty(&json!({ "annotations": rows }))
        .map_err(|error| render_load_error(&error.to_string()))?;
    blocks.push(Block::Text(records));
    Ok(blocks)
}

fn wire_size(bytes: &[u8]) -> usize {
    4 * bytes.len().div_ceil(3)
}

fn without_paths(text: &str, er_dir: &str) -> String {
    let dir = er_dir.trim_end_matches('/');
    if dir.is_empty() {
        return text.to_string();
    }
    text.replace(dir, "<bucket>")
}

#[cfg(test)]
mod tests;
