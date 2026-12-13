use serde::Serialize;

use crate::config::{Corner, PositionSettings};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    #[must_use]
    pub const fn new(origin: Point, size: Size) -> Self {
        Self {
            x: origin.x,
            y: origin.y,
            width: size.width,
            height: size.height,
        }
    }

    #[must_use]
    pub const fn size(self) -> Size {
        Size {
            width: self.width,
            height: self.height,
        }
    }

    const fn right(self) -> i32 {
        self.x + self.width
    }

    const fn bottom(self) -> i32 {
        self.y + self.height
    }
}

impl Corner {
    #[must_use]
    pub const fn is_right(self) -> bool {
        matches!(self, Self::TopRight | Self::BottomRight)
    }

    #[must_use]
    pub const fn is_bottom(self) -> bool {
        matches!(self, Self::BottomRight | Self::BottomLeft)
    }
}

/// 設定のディスプレイ番号のディスプレイ（負や範囲外ならメインのディスプレイ）
#[must_use]
pub fn pick_display<'a, T>(displays: &'a [T], index: i32, primary: &'a T) -> &'a T {
    usize::try_from(index)
        .ok()
        .and_then(|i| displays.get(i))
        .unwrap_or(primary)
}

/// 作業領域の設定の角から、余白の分だけ内側に置いたときの左上の座標
#[must_use]
pub const fn default_position(work_area: Rect, position: &PositionSettings, size: Size) -> Point {
    Point {
        x: if position.corner.is_right() {
            work_area.right() - size.width - position.margin_x
        } else {
            work_area.x + position.margin_x
        },
        y: if position.corner.is_bottom() {
            work_area.bottom() - size.height - position.margin_y
        } else {
            work_area.y + position.margin_y
        },
    }
}

#[must_use]
pub fn anchored_bounds(current: Rect, size: Size, corner: Corner) -> Option<Rect> {
    (current.size() != size).then(|| {
        let origin = Point {
            x: if corner.is_right() {
                current.right() - size.width
            } else {
                current.x
            },
            y: if corner.is_bottom() {
                current.bottom() - size.height
            } else {
                current.y
            },
        };
        Rect::new(origin, size)
    })
}

/// 画面が報告した内容の大きさを、ウィンドウに使える1px以上の整数に切り上げる
#[must_use]
pub fn content_size(width: f64, height: f64) -> Size {
    #[expect(clippy::cast_possible_truncation, reason = "1〜i32::MAXに収めてから整数にする")]
    let px = |v: f64| v.ceil().clamp(1.0, f64::from(i32::MAX)) as i32;
    Size {
        width: px(width),
        height: px(height),
    }
}

/// 作業領域に収まるように縮めて、真ん中に置く
#[must_use]
pub fn centered_within(work_area: Rect, size: Size) -> Rect {
    let width = size.width.min(work_area.width);
    let height = size.height.min(work_area.height);
    Rect {
        x: work_area.x + (work_area.width - width) / 2,
        y: work_area.y + (work_area.height - height) / 2,
        width,
        height,
    }
}

#[must_use]
pub fn stack_bounds(work_area: Rect, sizes: &[Size], gap: i32) -> Vec<Rect> {
    sizes
        .iter()
        .scan(work_area.bottom(), |bottom, size| {
            let rect = Rect {
                x: work_area.right() - size.width - gap,
                y: *bottom - size.height - gap,
                width: size.width,
                height: size.height,
            };
            *bottom = rect.y;
            Some(rect)
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Display {
    pub id: i64,
    pub name: String,
    pub size: Size,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DisplayInfo {
    pub index: usize,
    pub label: String,
}

fn display_label(display: &Display, index: usize, primary_id: i64) -> String {
    let name = if display.name.is_empty() {
        "ディスプレイ"
    } else {
        &display.name
    };
    let mark = if display.id == primary_id { " [メイン]" } else { "" };
    format!(
        "{}: {name} ({}x{}){mark}",
        index + 1,
        display.size.width,
        display.size.height
    )
}

#[must_use]
pub fn display_infos(displays: &[Display], primary_id: i64) -> Vec<DisplayInfo> {
    displays
        .iter()
        .enumerate()
        .map(|(index, d)| DisplayInfo {
            index,
            label: display_label(d, index, primary_id),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Rect = Rect {
        x: 100,
        y: 0,
        width: 1920,
        height: 1040,
    };
    const CLOCK: Size = Size { width: 200, height: 80 };

    fn position(corner: Corner) -> PositionSettings {
        PositionSettings {
            display: -1,
            corner,
            margin_x: 12,
            margin_y: 8,
        }
    }

    #[test]
    fn 作業領域に収まる大きさなら縮めずに真ん中に置く() {
        let size = Size {
            width: 860,
            height: 680,
        };
        assert_eq!(
            centered_within(WORK, size),
            Rect {
                x: 630,
                y: 180,
                width: 860,
                height: 680,
            }
        );
    }

    #[test]
    fn 作業領域より大きければ作業領域に縮める() {
        let small = Rect {
            x: 0,
            y: 0,
            width: 1280,
            height: 600,
        };
        let size = Size {
            width: 1400,
            height: 680,
        };
        assert_eq!(centered_within(small, size), small);
    }

    #[test]
    fn 範囲外や負の番号ならメインのディスプレイを選ぶ() {
        let displays = ["a", "b"];
        assert_eq!(*pick_display(&displays, 1, &"main"), "b");
        assert_eq!(*pick_display(&displays, 2, &"main"), "main");
        assert_eq!(*pick_display(&displays, -1, &"main"), "main");
    }

    #[test]
    fn 角から余白の分だけ内側に置く() {
        let at = |c| default_position(WORK, &position(c), CLOCK);
        assert_eq!(at(Corner::TopRight), Point { x: 1808, y: 8 });
        assert_eq!(at(Corner::TopLeft), Point { x: 112, y: 8 });
        assert_eq!(at(Corner::BottomRight), Point { x: 1808, y: 952 });
        assert_eq!(at(Corner::BottomLeft), Point { x: 112, y: 952 });
    }

    #[test]
    fn 角に近い辺を動かさずに大きさを変える() {
        let current = Rect::new(Point { x: 1000, y: 500 }, CLOCK);
        let bigger = Size {
            width: 250,
            height: 100,
        };
        assert_eq!(anchored_bounds(current, CLOCK, Corner::TopRight), None);
        assert_eq!(
            anchored_bounds(current, bigger, Corner::BottomRight),
            Some(Rect::new(Point { x: 950, y: 480 }, bigger))
        );
        assert_eq!(
            anchored_bounds(current, bigger, Corner::TopLeft),
            Some(Rect::new(Point { x: 1000, y: 500 }, bigger))
        );
    }

    #[test]
    fn 内容の大きさを1px以上の整数に切り上げる() {
        assert_eq!(content_size(199.2, 0.0), Size { width: 200, height: 1 });
        assert_eq!(content_size(f64::MAX, -5.0).width, i32::MAX);
    }

    #[test]
    fn 右下から上へ積み重ねる() {
        let small = Size {
            width: 300,
            height: 100,
        };
        let rects = stack_bounds(WORK, &[small, CLOCK], 12);
        assert_eq!(
            rects,
            [
                Rect::new(Point { x: 1708, y: 928 }, small),
                Rect::new(Point { x: 1808, y: 836 }, CLOCK),
            ]
        );
    }

    #[test]
    fn ディスプレイに番号と大きさとメインの印を付ける() {
        let displays = [
            Display {
                id: 1,
                name: "DELL".into(),
                size: Size {
                    width: 1920,
                    height: 1080,
                },
            },
            Display {
                id: 2,
                name: String::new(),
                size: Size {
                    width: 2560,
                    height: 1440,
                },
            },
        ];
        let labels: Vec<String> = display_infos(&displays, 2).into_iter().map(|d| d.label).collect();
        assert_eq!(labels, ["1: DELL (1920x1080)", "2: ディスプレイ (2560x1440) [メイン]"]);
    }
}
