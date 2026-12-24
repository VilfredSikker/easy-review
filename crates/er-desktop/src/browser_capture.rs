use std::io::Cursor;

use er_service::front_end::browser_annotations::{AssetError, AssetId, PngAsset, Rect, Size};
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat};

pub const CONTEXT_PADDING_CSS: f64 = 32.0;
pub const MAX_EDGE_PX: u32 = 1280;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaptureGeometry {
    pub target: Rect,
    pub marker: Rect,
    pub viewport: Size,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureError {
    DegenerateRect(&'static str),
    DegenerateViewport,
    EmptyImage,
    OutsideImage,
    Decode(String),
    Encode(String),
    Asset(AssetError),
}

impl std::fmt::Display for CaptureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DegenerateRect(which) => write!(f, "the {which} rectangle has no area"),
            Self::DegenerateViewport => f.write_str("the viewport has no width"),
            Self::EmptyImage => f.write_str("the snapshot is empty"),
            Self::OutsideImage => f.write_str("the target lies outside the snapshot"),
            Self::Decode(reason) => write!(f, "the snapshot did not decode: {reason}"),
            Self::Encode(reason) => write!(f, "the crop did not encode: {reason}"),
            Self::Asset(reason) => write!(f, "the crop is not a valid asset: {reason:?}"),
        }
    }
}

impl std::error::Error for CaptureError {}

fn checked(rect: Rect, which: &'static str) -> Result<Rect, CaptureError> {
    let finite = [rect.left, rect.top, rect.width, rect.height]
        .iter()
        .all(|v| v.is_finite());
    if finite && rect.width > 0.0 && rect.height > 0.0 {
        Ok(rect)
    } else {
        Err(CaptureError::DegenerateRect(which))
    }
}

fn union(a: Rect, b: Rect) -> Rect {
    let left = a.left.min(b.left);
    let top = a.top.min(b.top);
    let right = (a.left + a.width).max(b.left + b.width);
    let bottom = (a.top + a.height).max(b.top + b.height);
    Rect {
        left,
        top,
        width: right - left,
        height: bottom - top,
    }
}

fn clamp_edge(value: f64, limit: u32) -> u32 {
    value.clamp(0.0, f64::from(limit)) as u32
}

pub fn crop_region(
    geometry: &CaptureGeometry,
    image_width: u32,
    image_height: u32,
) -> Result<PixelRect, CaptureError> {
    if image_width == 0 || image_height == 0 {
        return Err(CaptureError::EmptyImage);
    }
    let viewport_width = geometry.viewport.width;
    if !viewport_width.is_finite() || viewport_width <= 0.0 {
        return Err(CaptureError::DegenerateViewport);
    }
    let target = checked(geometry.target, "target")?;
    let marker = checked(geometry.marker, "marker")?;
    let scale = f64::from(image_width) / viewport_width;
    let area = union(target, marker);
    let left = (area.left - CONTEXT_PADDING_CSS) * scale;
    let top = (area.top - CONTEXT_PADDING_CSS) * scale;
    let right = (area.left + area.width + CONTEXT_PADDING_CSS) * scale;
    let bottom = (area.top + area.height + CONTEXT_PADDING_CSS) * scale;
    if ![left, top, right, bottom].iter().all(|v| v.is_finite()) {
        return Err(CaptureError::DegenerateRect("target"));
    }
    let x0 = clamp_edge(left.floor(), image_width);
    let y0 = clamp_edge(top.floor(), image_height);
    let x1 = clamp_edge(right.ceil(), image_width);
    let y1 = clamp_edge(bottom.ceil(), image_height);
    if x1 <= x0 || y1 <= y0 {
        return Err(CaptureError::OutsideImage);
    }
    Ok(PixelRect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    })
}

pub fn fitted_size(width: u32, height: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= MAX_EDGE_PX {
        return (width, height);
    }
    let shrink = |side: u32| {
        let scaled = u64::from(side) * u64::from(MAX_EDGE_PX) / u64::from(longest);
        u32::try_from(scaled).unwrap_or(MAX_EDGE_PX).max(1)
    };
    (shrink(width), shrink(height))
}

pub fn crop_snapshot(
    png: &[u8],
    geometry: &CaptureGeometry,
    id: AssetId,
) -> Result<PngAsset, CaptureError> {
    let image = image::load_from_memory_with_format(png, ImageFormat::Png)
        .map_err(|e| CaptureError::Decode(e.to_string()))?;
    let region = crop_region(geometry, image.width(), image.height())?;
    let cropped = image.crop_imm(region.x, region.y, region.width, region.height);
    let (width, height) = fitted_size(region.width, region.height);
    let fitted = if (width, height) == (region.width, region.height) {
        cropped
    } else {
        cropped.resize_exact(width, height, FilterType::Triangle)
    };
    encode(&fitted, id)
}

fn encode(image: &DynamicImage, id: AssetId) -> Result<PngAsset, CaptureError> {
    let mut bytes = Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, ImageFormat::Png)
        .map_err(|e| CaptureError::Encode(e.to_string()))?;
    PngAsset::validate(id, bytes.into_inner()).map_err(CaptureError::Asset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn rect(left: f64, top: f64, width: f64, height: f64) -> Rect {
        Rect {
            left,
            top,
            width,
            height,
        }
    }

    fn geometry(target: Rect, marker: Rect, viewport_width: f64) -> CaptureGeometry {
        CaptureGeometry {
            target,
            marker,
            viewport: Size {
                width: viewport_width,
                height: 800.0,
            },
        }
    }

    fn centred() -> CaptureGeometry {
        geometry(
            rect(200.0, 300.0, 100.0, 50.0),
            rect(190.0, 290.0, 20.0, 20.0),
            1000.0,
        )
    }

    fn snapshot_png(width: u32, height: u32) -> Vec<u8> {
        let image = RgbaImage::from_fn(width, height, |x, y| {
            Rgba([(x % 256) as u8, (y % 256) as u8, 40, 255])
        });
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    fn id() -> AssetId {
        AssetId::derived("northwind/ledger capture")
    }

    #[test]
    fn crop_at_scale_one_pads_the_union_by_32_css_px() {
        let region = crop_region(&centred(), 1000, 800).unwrap();
        assert_eq!(
            region,
            PixelRect {
                x: 158,
                y: 258,
                width: 174,
                height: 124,
            }
        );
    }

    #[test]
    fn crop_at_scale_two_doubles_every_edge() {
        let region = crop_region(&centred(), 2000, 1600).unwrap();
        assert_eq!(
            region,
            PixelRect {
                x: 316,
                y: 516,
                width: 348,
                height: 248,
            }
        );
    }

    #[test]
    fn crop_at_retina_and_125_percent_zoom_scales_by_two_and_a_half() {
        let zoomed = geometry(
            rect(160.0, 240.0, 80.0, 40.0),
            rect(152.0, 232.0, 16.0, 16.0),
            800.0,
        );
        let region = crop_region(&zoomed, 2000, 1600).unwrap();
        assert_eq!(
            region,
            PixelRect {
                x: 300,
                y: 500,
                width: 380,
                height: 280,
            }
        );
    }

    #[test]
    fn crop_rounds_outward_at_fractional_scale() {
        let odd = geometry(
            rect(100.3, 100.3, 10.0, 10.0),
            rect(100.3, 100.3, 10.0, 10.0),
            1000.0,
        );
        let region = crop_region(&odd, 1500, 1200).unwrap();
        assert_eq!(region.x, 102);
        assert_eq!(region.x + region.width, 214);
    }

    #[test]
    fn crop_clamps_at_the_left_and_top_edges() {
        let corner = geometry(
            rect(5.0, 10.0, 40.0, 30.0),
            rect(0.0, 0.0, 20.0, 20.0),
            1000.0,
        );
        let region = crop_region(&corner, 1000, 800).unwrap();
        assert_eq!(
            region,
            PixelRect {
                x: 0,
                y: 0,
                width: 77,
                height: 72,
            }
        );
    }

    #[test]
    fn crop_clamps_at_the_right_and_bottom_edges() {
        let corner = geometry(
            rect(950.0, 760.0, 50.0, 40.0),
            rect(940.0, 750.0, 20.0, 20.0),
            1000.0,
        );
        let region = crop_region(&corner, 1000, 800).unwrap();
        assert_eq!(
            region,
            PixelRect {
                x: 908,
                y: 718,
                width: 92,
                height: 82,
            }
        );
    }

    #[test]
    fn a_target_larger_than_the_snapshot_crops_to_the_whole_image() {
        let huge = geometry(
            rect(-50.0, -50.0, 2000.0, 2000.0),
            rect(10.0, 10.0, 20.0, 20.0),
            1000.0,
        );
        let region = crop_region(&huge, 1000, 800).unwrap();
        assert_eq!(
            region,
            PixelRect {
                x: 0,
                y: 0,
                width: 1000,
                height: 800,
            }
        );
    }

    #[test]
    fn a_target_wholly_outside_the_snapshot_is_an_error() {
        let below = geometry(
            rect(100.0, 2000.0, 50.0, 50.0),
            rect(100.0, 2000.0, 20.0, 20.0),
            1000.0,
        );
        assert_eq!(
            crop_region(&below, 1000, 800),
            Err(CaptureError::OutsideImage)
        );
        let left = geometry(
            rect(-500.0, 100.0, 50.0, 50.0),
            rect(-500.0, 100.0, 20.0, 20.0),
            1000.0,
        );
        assert_eq!(
            crop_region(&left, 1000, 800),
            Err(CaptureError::OutsideImage)
        );
    }

    #[test]
    fn degenerate_rects_are_errors() {
        let good = rect(10.0, 10.0, 10.0, 10.0);
        let bad = [
            rect(10.0, 10.0, 0.0, 10.0),
            rect(10.0, 10.0, 10.0, 0.0),
            rect(10.0, 10.0, -5.0, 10.0),
            rect(10.0, 10.0, 10.0, -5.0),
            rect(f64::NAN, 10.0, 10.0, 10.0),
            rect(10.0, f64::NAN, 10.0, 10.0),
            rect(10.0, 10.0, f64::NAN, 10.0),
            rect(10.0, 10.0, 10.0, f64::INFINITY),
            rect(f64::NEG_INFINITY, 10.0, 10.0, 10.0),
            rect(f64::MAX, 10.0, f64::MAX, 10.0),
        ];
        for rect in bad {
            assert!(
                crop_region(&geometry(rect, good, 1000.0), 1000, 800).is_err(),
                "target {rect:?}"
            );
            assert!(
                crop_region(&geometry(good, rect, 1000.0), 1000, 800).is_err(),
                "marker {rect:?}"
            );
        }
    }

    #[test]
    fn a_degenerate_viewport_or_image_is_an_error() {
        let base = centred();
        for width in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let mut g = base;
            g.viewport.width = width;
            assert_eq!(
                crop_region(&g, 1000, 800),
                Err(CaptureError::DegenerateViewport)
            );
        }
        assert_eq!(crop_region(&base, 0, 800), Err(CaptureError::EmptyImage));
        assert_eq!(crop_region(&base, 1000, 0), Err(CaptureError::EmptyImage));
        assert!(crop_region(&base, 1000, 800).is_ok());
        let tiny = geometry(base.target, base.marker, f64::MIN_POSITIVE);
        assert!(crop_region(&tiny, 1000, 800).is_err());
    }

    #[test]
    fn fitted_size_caps_the_longest_edge_and_keeps_the_aspect() {
        assert_eq!(fitted_size(800, 600), (800, 600));
        assert_eq!(fitted_size(1280, 1280), (1280, 1280));
        assert_eq!(fitted_size(2560, 1440), (1280, 720));
        assert_eq!(fitted_size(1000, 3000), (426, 1280));
        assert_eq!(fitted_size(5000, 2), (1280, 1));
    }

    #[test]
    fn crop_snapshot_returns_a_png_asset_of_the_cropped_size() {
        let asset = crop_snapshot(&snapshot_png(2000, 1600), &centred(), id()).unwrap();
        assert_eq!((asset.width(), asset.height()), (348, 248));
        assert_eq!(asset.id(), &id());
        let decoded = image::load_from_memory_with_format(asset.bytes(), ImageFormat::Png)
            .unwrap()
            .to_rgba8();
        assert_eq!(
            decoded.get_pixel(0, 0),
            &Rgba([(316 % 256) as u8, (516 % 256) as u8, 40, 255])
        );
    }

    #[test]
    fn crop_snapshot_resizes_a_large_crop_to_1280_px() {
        let whole = geometry(
            rect(0.0, 0.0, 1000.0, 800.0),
            rect(0.0, 0.0, 20.0, 20.0),
            1000.0,
        );
        let asset = crop_snapshot(&snapshot_png(2560, 2048), &whole, id()).unwrap();
        assert_eq!((asset.width(), asset.height()), (1280, 1024));
    }

    #[test]
    fn crop_snapshot_rejects_bytes_that_are_not_a_png() {
        assert!(matches!(
            crop_snapshot(b"GIF89a not a png", &centred(), id()),
            Err(CaptureError::Decode(_))
        ));
        assert!(matches!(
            crop_snapshot(&[], &centred(), id()),
            Err(CaptureError::Decode(_))
        ));
    }

    #[test]
    fn crop_snapshot_reports_degenerate_geometry_without_panicking() {
        let nan = geometry(
            rect(f64::NAN, 0.0, 10.0, 10.0),
            rect(0.0, 0.0, 10.0, 10.0),
            1000.0,
        );
        assert_eq!(
            crop_snapshot(&snapshot_png(100, 80), &nan, id()),
            Err(CaptureError::DegenerateRect("target"))
        );
    }
}
