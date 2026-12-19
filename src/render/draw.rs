use crate::events::{AgentPhase, MediaStatus, NotificationItem, NotificationKind};
use crate::island::{
    ActiveTab, ControlAction, IslandModel, IslandVisualState, RectF,
};
use crate::render::engine::RenderEngine;
use std::f32::consts::PI;
use windows::core::Interface;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1Factory1, ID2D1Geometry, ID2D1PathGeometry, ID2D1SolidColorBrush,
    ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL,
    D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_INTERPOLATION_MODE_LINEAR,
    D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_LINE_JOIN_ROUND, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES1, D2D1_SWEEP_DIRECTION_CLOCKWISE,
};
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, DWRITE_MEASURING_MODE_NATURAL};

// Deliberate Obsidian + Crisp Neutral + Semantic Accent Palette (WCAG AA+ on #09090B)
const COL_SHELL: D2D1_COLOR_F = rgba(0.035, 0.035, 0.043, 0.985); // #09090B obsidian
const COL_TEXT_PRIMARY: D2D1_COLOR_F = rgba(0.980, 0.980, 0.985, 1.0); // #FAFAFA (19.4:1)
const COL_TEXT_SECONDARY: D2D1_COLOR_F = rgba(0.655, 0.655, 0.700, 1.0); // #A7A7B2 (~8.1:1)
const COL_TEXT_MUTED: D2D1_COLOR_F = rgba(0.550, 0.550, 0.600, 1.0); // #8C8C99 (~6.0:1)
const COL_SURFACE_SUBTLE: D2D1_COLOR_F = rgba(1.0, 1.0, 1.0, 0.075);
const COL_SURFACE_HOVER: D2D1_COLOR_F = rgba(1.0, 1.0, 1.0, 0.14);
const COL_SURFACE_PRESSED: D2D1_COLOR_F = rgba(1.0, 1.0, 1.0, 0.22);
const COL_TRACK: D2D1_COLOR_F = rgba(1.0, 1.0, 1.0, 0.16);
const COL_FOCUS_RING: D2D1_COLOR_F = rgba(0.376, 0.647, 0.980, 0.95); // #60A5FA
const COL_ACCENT_BLUE: D2D1_COLOR_F = rgba(0.220, 0.741, 0.973, 1.0); // #38BDF8
const COL_ACCENT_PINK: D2D1_COLOR_F = rgba(0.957, 0.286, 0.616, 1.0); // #F4499D
const COL_ACCENT_GREEN: D2D1_COLOR_F = rgba(0.204, 0.827, 0.600, 1.0); // #34D399
const COL_ACCENT_AMBER: D2D1_COLOR_F = rgba(0.984, 0.749, 0.141, 1.0); // #FBBF24
const COL_ACCENT_RED: D2D1_COLOR_F = rgba(0.973, 0.443, 0.443, 1.0); // #F87171

const fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

fn with_alpha(c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a: (c.a * a).clamp(0.0, 1.0),
    }
}

fn d2d_rect(r: RectF) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.right(),
        bottom: r.bottom(),
    }
}

fn brush(ctx: &ID2D1DeviceContext, col: D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> {
    unsafe { ctx.CreateSolidColorBrush(&col, None).ok() }
}

fn draw_text(
    ctx: &ID2D1DeviceContext,
    fmt: &IDWriteTextFormat,
    text: &str,
    rect: RectF,
    col: D2D1_COLOR_F,
) {
    if text.is_empty() || rect.w <= 1.0 || rect.h <= 1.0 {
        return;
    }
    let Some(b) = brush(ctx, col) else { return };
    let utf16: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        ctx.DrawText(
            &utf16,
            fmt,
            &d2d_rect(rect),
            &b,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

/// Builds a single seamless closed path for the Notch / Island silhouette.
/// - `mode_blend = 0.0`: MacBook/Alcove concave Bezier ears merging flush with the top bezel.
/// - `mode_blend = 1.0`: Floating Dynamic Island pill with rounded top and bottom corners.
fn build_shell_path(
    factory: &ID2D1Factory1,
    r: RectF,
    mode_blend: f32,
) -> Option<ID2D1PathGeometry> {
    unsafe {
        let geom = factory.CreatePathGeometry().ok()?;
        let sink = geom.Open().ok()?;

        let left = r.x;
        let right = r.right();
        let top = r.y;
        let bottom = r.bottom();
        let w = r.w.max(8.0);
        let h = r.h.max(4.0);

        let bottom_r = (h * 0.36).clamp(8.0, 24.0).min(w * 0.45).min(h * 0.5);

        if mode_blend < 0.85 {
            // Notch silhouette with smooth G2 concave top ears + rounded bottom corners
            let notch_factor = 1.0 - (mode_blend / 0.85).clamp(0.0, 1.0);
            let ear_r = ((h * 0.28).clamp(6.0, 14.0) * notch_factor).min(24.0);
            let top_r = ((h * 0.34).clamp(6.0, 20.0) * (1.0 - notch_factor)).min(h * 0.5);
            // Circular quarter-arc Bezier handle constant: 1 - 0.5522847 = 0.4477153
            let k = 0.4477;

            if ear_r > 0.5 {
                sink.BeginFigure(
                    D2D_POINT_2F {
                        x: left - ear_r,
                        y: top,
                    },
                    D2D1_FIGURE_BEGIN_FILLED,
                );
                // Top-left concave Bezier curve flowing from bezel into left vertical wall
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: D2D_POINT_2F {
                        x: left - ear_r * k,
                        y: top,
                    },
                    point2: D2D_POINT_2F {
                        x: left,
                        y: top + ear_r * k,
                    },
                    point3: D2D_POINT_2F {
                        x: left,
                        y: top + ear_r,
                    },
                });
            } else {
                sink.BeginFigure(
                    D2D_POINT_2F {
                        x: left + top_r,
                        y: top,
                    },
                    D2D1_FIGURE_BEGIN_FILLED,
                );
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: D2D_POINT_2F {
                        x: left,
                        y: top + top_r,
                    },
                    size: D2D_SIZE_F {
                        width: top_r,
                        height: top_r,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: windows::Win32::Graphics::Direct2D::D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
            }

            // Left wall down to bottom-left corner
            sink.AddLine(D2D_POINT_2F {
                x: left,
                y: bottom - bottom_r,
            });
            // Bottom-left rounded corner (counter-clockwise in Y-down coordinates)
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: D2D_POINT_2F {
                    x: left + bottom_r,
                    y: bottom,
                },
                size: D2D_SIZE_F {
                    width: bottom_r,
                    height: bottom_r,
                },
                rotationAngle: 0.0,
                sweepDirection:
                    windows::Win32::Graphics::Direct2D::D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });

            // Bottom edge
            sink.AddLine(D2D_POINT_2F {
                x: right - bottom_r,
                y: bottom,
            });
            // Bottom-right rounded corner
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: D2D_POINT_2F {
                    x: right,
                    y: bottom - bottom_r,
                },
                size: D2D_SIZE_F {
                    width: bottom_r,
                    height: bottom_r,
                },
                rotationAngle: 0.0,
                sweepDirection:
                    windows::Win32::Graphics::Direct2D::D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });

            if ear_r > 0.5 {
                sink.AddLine(D2D_POINT_2F {
                    x: right,
                    y: top + ear_r,
                });
                // Top-right concave Bezier curve flowing back out onto screen bezel
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: D2D_POINT_2F {
                        x: right,
                        y: top + ear_r * k,
                    },
                    point2: D2D_POINT_2F {
                        x: right + ear_r * k,
                        y: top,
                    },
                    point3: D2D_POINT_2F {
                        x: right + ear_r,
                        y: top,
                    },
                });
            } else {
                sink.AddLine(D2D_POINT_2F {
                    x: right,
                    y: top + top_r,
                });
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: D2D_POINT_2F {
                        x: right - top_r,
                        y: top,
                    },
                    size: D2D_SIZE_F {
                        width: top_r,
                        height: top_r,
                    },
                    rotationAngle: 0.0,
                    sweepDirection:
                        windows::Win32::Graphics::Direct2D::D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
            }

            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        } else {
            // Pure floating Island pill
            let radius = (h * 0.5).min(26.0).min(w * 0.5);
            sink.BeginFigure(
                D2D_POINT_2F {
                    x: left + radius,
                    y: top,
                },
                D2D1_FIGURE_BEGIN_FILLED,
            );
            sink.AddLine(D2D_POINT_2F {
                x: right - radius,
                y: top,
            });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: D2D_POINT_2F {
                    x: right,
                    y: top + radius,
                },
                size: D2D_SIZE_F {
                    width: radius,
                    height: radius,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(D2D_POINT_2F {
                x: right,
                y: bottom - radius,
            });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: D2D_POINT_2F {
                    x: right - radius,
                    y: bottom,
                },
                size: D2D_SIZE_F {
                    width: radius,
                    height: radius,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(D2D_POINT_2F {
                x: left + radius,
                y: bottom,
            });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: D2D_POINT_2F {
                    x: left,
                    y: bottom - radius,
                },
                size: D2D_SIZE_F {
                    width: radius,
                    height: radius,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(D2D_POINT_2F {
                x: left,
                y: top + radius,
            });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: D2D_POINT_2F {
                    x: left + radius,
                    y: top,
                },
                size: D2D_SIZE_F {
                    width: radius,
                    height: radius,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        }

        sink.Close().ok()?;
        Some(geom.into())
    }
}

pub fn render_island(engine: &RenderEngine, model: &IslandModel) {
    let ctx = &engine.d2d_ctx;
    let factory = &engine.d2d_factory;
    let r = model.current_rect();

    // 1. Multi-layer soft GPU drop shadow using exact silhouette contour
    if model.shadow_strength > 0.02 && !model.hidden {
        const SHADOW_STEPS: [(f32, f32, f32); 5] = [
            (1.5, 2.0, 0.24),
            (3.5, 4.5, 0.16),
            (6.5, 7.5, 0.10),
            (10.5, 11.0, 0.055),
            (15.0, 15.0, 0.025),
        ];
        for (spread, dy, weight) in SHADOW_STEPS {
            let sr = RectF::new(
                r.x - spread,
                if model.mode_blend < 0.2 {
                    0.0
                } else {
                    r.y + dy * 0.4 - spread * 0.25
                },
                r.w + spread * 2.0,
                r.h + dy + spread * 0.65,
            );
            if let Some(shadow_geom) = build_shell_path(factory, sr, model.mode_blend) {
                if let Some(sb) = brush(ctx, rgba(0.0, 0.0, 0.0, weight * model.shadow_strength)) {
                    unsafe {
                        ctx.FillGeometry(&shadow_geom, &sb, None);
                    }
                }
            }
        }
    }

    // 2. Main obsidian shell fill + subtle hairline rim
    let Some(shell_geom) = build_shell_path(factory, r, model.mode_blend) else {
        return;
    };

    if let Some(shell_brush) = brush(ctx, COL_SHELL) {
        unsafe {
            ctx.FillGeometry(&shell_geom, &shell_brush, None);
        }
    }

    // Semantic rim accent (subtle 1px hairline border so obsidian notch reads cleanly even on dark wallpapers)
    let rim_col = match model.current_state {
        IslandVisualState::VolumeHud if model.volume_muted => with_alpha(COL_ACCENT_RED, 0.42),
        IslandVisualState::NotificationBanner => match model.active_banner().map(|b| b.kind) {
            Some(NotificationKind::AudioDevice) => with_alpha(COL_ACCENT_GREEN, 0.40),
            Some(NotificationKind::Power) => with_alpha(COL_ACCENT_AMBER, 0.40),
            _ => with_alpha(COL_ACCENT_BLUE, 0.36),
        },
        IslandVisualState::AgentWorking => {
            if model.agent.phase == AgentPhase::Error {
                with_alpha(COL_ACCENT_AMBER, 0.48)
            } else {
                // Subtle cyan-to-magenta breathing rim while Antigravity agent is working!
                let pulse = 0.5 + 0.5 * (model.dragon.elapsed * 3.2).sin();
                rgba(
                    0.22 + (0.95 - 0.22) * pulse,
                    0.74 + (0.29 - 0.74) * pulse,
                    0.97 + (0.62 - 0.97) * pulse,
                    0.34 + 0.16 * pulse,
                )
            }
        }
        IslandVisualState::AgentNeedsInput => {
            let pulse = 0.5 + 0.5 * (model.dragon.elapsed * 3.6).sin();
            if model.agent.phase == AgentPhase::WaitingQuestion {
                with_alpha(COL_ACCENT_AMBER, 0.38 + 0.22 * pulse)
            } else {
                with_alpha(COL_ACCENT_BLUE, 0.38 + 0.22 * pulse)
            }
        }
        IslandVisualState::AgentDone => with_alpha(COL_ACCENT_GREEN, 0.44),
        IslandVisualState::AgentIdle => with_alpha(COL_ACCENT_BLUE, 0.20),
        IslandVisualState::Idle if model.config.minimal_idle_notch => {
            rgba(1.0, 1.0, 1.0, 0.065)
        }
        _ => rgba(1.0, 1.0, 1.0, if model.hidden { 0.06 } else { 0.11 }),
    };

    if let Some(rim_brush) = brush(ctx, rim_col) {
        unsafe {
            ctx.DrawGeometry(&shell_geom, &rim_brush, 1.0, None);
        }
    }

    if model.hidden {
        return;
    }

    // 3. Push geometric mask layer so ALL inner content clips crisply inside the notch curves!
    let shell_as_geom: ID2D1Geometry = shell_geom.cast().expect("path to geometry");
    let layer_params = D2D1_LAYER_PARAMETERS1 {
        contentBounds: d2d_rect(r.inflated(24.0, 10.0)),
        geometricMask: std::mem::ManuallyDrop::new(Some(shell_as_geom.clone())),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: Matrix3x2 {
            M11: 1.0,
            M12: 0.0,
            M21: 0.0,
            M22: 1.0,
            M31: 0.0,
            M32: 0.0,
        },
        opacity: model.content_alpha.clamp(0.0, 1.0),
        opacityBrush: std::mem::ManuallyDrop::new(None),
        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
    };

    unsafe {
        ctx.PushLayer(&layer_params, None);
    }

    match model.current_state {
        IslandVisualState::Idle => draw_idle(engine, model, r),
        IslandVisualState::AgentIdle => draw_agent_idle(engine, model, r),
        IslandVisualState::AgentWorking => draw_agent_working(engine, model, r),
        IslandVisualState::AgentNeedsInput => draw_agent_needs_input(engine, model, r),
        IslandVisualState::AgentDone => draw_agent_done(engine, model, r),
        IslandVisualState::MediaMini => draw_media_mini(engine, model, r),
        IslandVisualState::VolumeHud => draw_volume_hud(engine, model, r),
        IslandVisualState::NotificationBanner => draw_notification_banner(engine, model, r),
        IslandVisualState::Expanded => draw_expanded(engine, model, r),
        IslandVisualState::Hidden => {}
    }

    unsafe {
        ctx.PopLayer();
        // Drop manually-dropped COM reference in layer_params safely
        let mut lp = layer_params;
        std::mem::ManuallyDrop::drop(&mut lp.geometricMask);
    }
}

fn draw_idle(engine: &RenderEngine, model: &IslandModel, r: RectF) {
    // Blank MacBook hardware notch mode: completely clean obsidian cutout until used or hovered
    if model.config.minimal_idle_notch {
        return;
    }

    let ctx = &engine.d2d_ctx;
    let cy = r.y + r.h * 0.5;

    // Subtle status dot on left
    let dot_col = if model.power.is_charging {
        COL_ACCENT_GREEN
    } else if model.power.has_battery && model.power.percent <= 20 {
        COL_ACCENT_AMBER
    } else if !model.notifications.is_empty() {
        COL_ACCENT_BLUE
    } else {
        rgba(1.0, 1.0, 1.0, 0.28)
    };
    if let Some(b) = brush(ctx, dot_col) {
        unsafe {
            ctx.FillEllipse(
                &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: r.x + 18.0,
                        y: cy,
                    },
                    radiusX: 3.0,
                    radiusY: 3.0,
                },
                &b,
            );
        }
    }

    // Clock text left-center
    draw_text(
        ctx,
        &engine.formats.caption,
        &model.clock_text,
        RectF::new(r.x + 28.0, r.y, 56.0, r.h),
        COL_TEXT_PRIMARY,
    );

    // Right side: Battery icon + percentage (or unread alert count)
    if model.power.has_battery {
        let pct_str = format!("{}%", model.power.percent);
        draw_text(
            ctx,
            &engine.formats.caption_right,
            &pct_str,
            RectF::new(r.right() - 78.0, r.y, 38.0, r.h),
            COL_TEXT_SECONDARY,
        );
        draw_battery_icon(
            ctx,
            r.right() - 34.0,
            cy - 5.5,
            model.power.percent,
            model.power.is_charging,
        );
    } else if !model.notifications.is_empty() {
        let label = format!("{} new", model.notifications.len());
        draw_text(
            ctx,
            &engine.formats.caption_right,
            &label,
            RectF::new(r.right() - 72.0, r.y, 58.0, r.h),
            COL_ACCENT_BLUE,
        );
    } else {
        let label = model.config.mode.label();
        draw_text(
            ctx,
            &engine.formats.micro,
            label,
            RectF::new(r.right() - 48.0, r.y, 36.0, r.h),
            COL_TEXT_MUTED,
        );
    }
}

fn draw_agent_idle(engine: &RenderEngine, model: &IslandModel, r: RectF) {
    let ctx = &engine.d2d_ctx;
    let cy = r.y + r.h * 0.5;

    // Left: crisp 30x26 pixel dragon mascot (exact 32:28 aspect ratio, nearest-neighbor!)
    let dragon_rect = RectF::new(r.x + 12.0, cy - 13.0, 30.0, 26.0);
    engine.dragon_atlas.draw(
        ctx,
        &model.dragon,
        model.agent.phase,
        model.reduced_motion,
        d2d_rect(dragon_rect),
    );

    // Subtle status label on right (Default style A: Dragon left + clean minimal status right)
    let (status_txt, dot_col) = if model.dragon.is_petting() {
        ("Happy!", COL_ACCENT_PINK)
    } else if model.dragon.is_sleepy(model.agent.phase) {
        ("Sleepy", COL_TEXT_MUTED)
    } else {
        ("Idle", COL_ACCENT_BLUE)
    };

    if let Some(b) = brush(ctx, dot_col) {
        unsafe {
            ctx.FillEllipse(
                &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: r.right() - 56.0,
                        y: cy,
                    },
                    radiusX: 3.0,
                    radiusY: 3.0,
                },
                &b,
            );
        }
    }

    draw_text(
        ctx,
        &engine.formats.caption_right,
        status_txt,
        RectF::new(r.right() - 52.0, r.y, 38.0, r.h),
        if model.dragon.is_petting() {
            COL_ACCENT_PINK
        } else {
            COL_TEXT_SECONDARY
        },
    );
}

fn draw_agent_working(engine: &RenderEngine, model: &IslandModel, r: RectF) {
    let ctx = &engine.d2d_ctx;
    let cy = r.y + r.h * 0.5;

    // Left: crisp flying/leaning dragon (34x30 DIP) with trailing pixel energy sparks
    let dragon_rect = RectF::new(r.x + 12.0, cy - 15.0, 34.0, 30.0);
    engine.dragon_atlas.draw(
        ctx,
        &model.dragon,
        model.agent.phase,
        model.reduced_motion,
        d2d_rect(dragon_rect),
    );

    // Middle: live action label (Thinking..., Editing code, Running command, etc.)
    let label = if model.dragon.is_petting() {
        "Happy!"
    } else if model.agent.action_label.is_empty() {
        "Thinking..."
    } else {
        &model.agent.action_label
    };
    let text_col = if model.agent.phase == AgentPhase::Error {
        COL_ACCENT_AMBER
    } else {
        COL_TEXT_PRIMARY
    };
    let stop_btn = model
        .controls
        .iter()
        .find(|c| c.action == ControlAction::AgentStop);
    let label_right_pad = if stop_btn.is_some() { 134.0 } else { 100.0 };
    draw_text(
        ctx,
        &engine.formats.caption,
        label,
        RectF::new(r.x + 54.0, r.y, r.w - label_right_pad, r.h),
        text_col,
    );

    // Animated pixel wave dots next to Stop icon button (or right edge if Error state)
    let dot_cols = [COL_ACCENT_BLUE, rgba(0.62, 0.48, 0.98, 1.0), COL_ACCENT_PINK];
    let dots_start_x = if stop_btn.is_some() {
        r.right() - 68.0
    } else {
        r.right() - 40.0
    };
    for (i, col) in dot_cols.iter().enumerate() {
        let wave = if model.reduced_motion {
            0.0
        } else {
            ((model.dragon.elapsed * 7.0) - (i as f32 * 0.85)).sin() * 2.5
        };
        let dx = dots_start_x + (i as f32) * 9.0;
        let dy = cy - 2.0 + wave;
        if let Some(b) = brush(ctx, *col) {
            unsafe {
                ctx.FillRectangle(&d2d_rect(RectF::new(dx, dy, 4.0, 4.0)), &b);
            }
        }
    }

    // Crisp icon-only Stop/Pause button (shown ONLY while agent is working)
    if let Some(stop_btn) = stop_btn {
        draw_tinted_icon_button(
            ctx,
            model,
            stop_btn.action,
            stop_btn.rect,
            8.0,
            COL_ACCENT_RED,
            false,
        );
        draw_stop_icon(ctx, stop_btn.rect, COL_ACCENT_RED);
    }
}

fn draw_agent_needs_input(engine: &RenderEngine, model: &IslandModel, r: RectF) {
    let ctx = &engine.d2d_ctx;
    let cy = r.y + r.h * 0.5;
    let is_question = model.agent.phase == AgentPhase::WaitingQuestion;
    let accent = if is_question {
        COL_ACCENT_AMBER
    } else {
        COL_ACCENT_BLUE
    };

    // Left: attentive right-facing pixel dragon
    let dragon_rect = RectF::new(r.x + 12.0, cy - 20.0, 44.0, 39.0);
    engine.dragon_atlas.draw(
        ctx,
        &model.dragon,
        model.agent.phase,
        model.reduced_motion,
        d2d_rect(dragon_rect),
    );

    // Middle: clear heading + real question or plan summary (clicking opens Antigravity)
    let tx = r.x + 64.0;
    let tw = (r.right() - 52.0 - tx).max(90.0);
    let title = if is_question {
        "Question for you"
    } else {
        "Plan ready to proceed"
    };
    draw_text(
        ctx,
        &engine.formats.title,
        title,
        RectF::new(tx, r.y + 12.0, tw, 20.0),
        accent,
    );
    let body = if !model.agent.question_text.is_empty() {
        model.agent.question_text.as_str()
    } else if is_question {
        "Click to answer in Antigravity"
    } else {
        "Click to review & proceed in Antigravity"
    };
    draw_text(
        ctx,
        &engine.formats.micro,
        body,
        RectF::new(tx, r.y + 34.0, tw, 18.0),
        COL_TEXT_SECONDARY,
    );

    // Right: Icon-only Apply/Proceed button (ONLY shown when requesting user verification)
    if let Some(btn) = model
        .controls
        .iter()
        .find(|c| c.action == ControlAction::AgentProceed)
    {
        draw_tinted_icon_button(ctx, model, btn.action, btn.rect, 9.0, COL_ACCENT_GREEN, false);
        draw_proceed_icon(ctx, btn.rect, COL_ACCENT_GREEN);
    }
}

fn draw_agent_done(engine: &RenderEngine, model: &IslandModel, r: RectF) {
    let ctx = &engine.d2d_ctx;
    let cy = r.y + r.h * 0.5;

    // Left: joyful hopping dragon with confetti
    let dragon_rect = RectF::new(r.x + 14.0, cy - 20.0, 44.0, 39.0);
    engine.dragon_atlas.draw(
        ctx,
        &model.dragon,
        AgentPhase::Done,
        model.reduced_motion,
        d2d_rect(dragon_rect),
    );

    let tx = r.x + 66.0;
    let tw = (r.right() - 18.0 - tx).max(80.0);
    draw_text(
        ctx,
        &engine.formats.title,
        "Antigravity finished",
        RectF::new(tx, r.y + 10.0, tw, 20.0),
        COL_ACCENT_GREEN,
    );
    let sub = if model.agent.last_prompt.is_empty() {
        "Ready for your next prompt".to_string()
    } else {
        model.agent.last_prompt.clone()
    };
    draw_text(
        ctx,
        &engine.formats.micro,
        &sub,
        RectF::new(tx, r.y + 31.0, tw, 16.0),
        COL_TEXT_SECONDARY,
    );
}

fn draw_media_mini(engine: &RenderEngine, model: &IslandModel, r: RectF) {
    let ctx = &engine.d2d_ctx;
    let cy = r.y + r.h * 0.5;

    // Left: 20x20 rounded album art thumbnail
    let art_rect = RectF::new(r.x + 12.0, cy - 10.0, 20.0, 20.0);
    draw_album_art(engine, art_rect, 5.0);

    // Middle: concise track title
    draw_text(
        ctx,
        &engine.formats.caption,
        &model.media.title,
        RectF::new(r.x + 40.0, r.y, r.w - 94.0, r.h),
        COL_TEXT_PRIMARY,
    );

    // Right: live 5-bar mini audio spectrum
    let is_playing = model.media.status == MediaStatus::Playing;
    draw_spectrum_bars(
        ctx,
        RectF::new(r.right() - 46.0, cy - 8.0, 34.0, 16.0),
        &model.smooth_spectrum[..5],
        is_playing,
        COL_ACCENT_GREEN,
    );
}

fn draw_volume_hud(engine: &RenderEngine, model: &IslandModel, r: RectF) {
    let ctx = &engine.d2d_ctx;
    let cy = r.y + r.h * 0.5;

    // Left speaker icon (inside tinted pill when muted)
    if model.volume_muted {
        let pill = D2D1_ROUNDED_RECT {
            rect: d2d_rect(RectF::new(r.x + 12.0, cy - 11.0, 34.0, 22.0)),
            radiusX: 11.0,
            radiusY: 11.0,
        };
        if let Some(b) = brush(ctx, with_alpha(COL_ACCENT_RED, 0.22)) {
            unsafe { ctx.FillRoundedRectangle(&pill, &b) };
        }
        draw_speaker_icon(
            &engine.d2d_factory,
            ctx,
            r.x + 21.0,
            cy - 7.0,
            0.0,
            true,
            COL_ACCENT_RED,
        );
    } else {
        draw_speaker_icon(
            &engine.d2d_factory,
            ctx,
            r.x + 16.0,
            cy - 7.0,
            model.volume_level,
            false,
            COL_TEXT_PRIMARY,
        );
    }

    // Progress bar capsule
    let bar_x = if model.volume_muted {
        r.x + 56.0
    } else {
        r.x + 44.0
    };
    let bar_w = r.w - (bar_x - r.x) - 58.0;
    let bar_rect = RectF::new(bar_x, cy - 3.5, bar_w.max(40.0), 7.0);
    let fill_col = if model.volume_muted {
        with_alpha(COL_ACCENT_RED, 0.55)
    } else {
        COL_TEXT_PRIMARY
    };
    draw_capsule_bar(
        ctx,
        bar_rect,
        if model.volume_muted {
            0.0
        } else {
            model.volume_level
        },
        fill_col,
    );

    // Value label right
    let (label, col) = if model.volume_muted {
        ("Muted".to_string(), COL_ACCENT_RED)
    } else {
        (
            format!("{}%", (model.volume_level * 100.0).round() as u32),
            COL_TEXT_PRIMARY,
        )
    };
    draw_text(
        ctx,
        &engine.formats.hud_value,
        &label,
        RectF::new(r.right() - 56.0, r.y, 44.0, r.h),
        col,
    );
}

fn draw_notification_banner(engine: &RenderEngine, model: &IslandModel, r: RectF) {
    let Some(item) = model.active_banner() else {
        return;
    };
    let ctx = &engine.d2d_ctx;
    let accent = notif_accent(item.kind);

    // Left category icon badge
    let badge = RectF::new(r.x + 16.0, r.y + (r.h - 40.0) * 0.5, 40.0, 40.0);
    let badge_rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(badge),
        radiusX: 11.0,
        radiusY: 11.0,
    };
    if let Some(b) = brush(ctx, with_alpha(accent, 0.16)) {
        unsafe { ctx.FillRoundedRectangle(&badge_rr, &b) };
    }
    draw_notif_icon(&engine.d2d_factory, ctx, badge, item.kind, accent);

    // Text stack
    let text_x = badge.right() + 12.0;
    let text_w = (r.right() - 46.0 - text_x).max(80.0);
    draw_text(
        ctx,
        &engine.formats.micro,
        &item.app_name,
        RectF::new(text_x, r.y + 12.0, text_w, 15.0),
        accent,
    );
    draw_text(
        ctx,
        &engine.formats.title,
        &item.title,
        RectF::new(text_x, r.y + 27.0, text_w, 20.0),
        COL_TEXT_PRIMARY,
    );
    if !item.body.is_empty() {
        draw_text(
            ctx,
            &engine.formats.subtitle,
            &item.body,
            RectF::new(text_x, r.y + 48.0, text_w, 18.0),
            COL_TEXT_SECONDARY,
        );
    }

    // Dismiss button
    if let Some(ctrl) = model
        .controls
        .iter()
        .find(|c| c.action == ControlAction::DismissBanner)
    {
        draw_icon_button_bg(ctx, model, ctrl.action, ctrl.rect, 13.0);
        draw_close_x(ctx, ctrl.rect, COL_TEXT_SECONDARY);
    }
}

fn draw_expanded(engine: &RenderEngine, model: &IslandModel, r: RectF) {
    let ctx = &engine.d2d_ctx;

    // --- Header bar: Tabs + Mode Toggle + Close ---
    if let Some(tab_ag) = model
        .controls
        .iter()
        .find(|c| c.action == ControlAction::TabAgent)
    {
        let active = model.active_tab == ActiveTab::Agent;
        draw_pill_button(engine, model, tab_ag.action, tab_ag.rect, "Agent", active);
    }

    if let Some(tab_np) = model
        .controls
        .iter()
        .find(|c| c.action == ControlAction::TabNowPlaying)
    {
        let active = model.active_tab == ActiveTab::NowPlaying;
        draw_pill_button(engine, model, tab_np.action, tab_np.rect, "Media", active);
    }

    if let Some(tab_nt) = model
        .controls
        .iter()
        .find(|c| c.action == ControlAction::TabNotifications)
    {
        let active = model.active_tab == ActiveTab::Notifications;
        let label = if model.notifications.is_empty() {
            "Alerts".to_string()
        } else {
            format!("Alerts ({})", model.notifications.len())
        };
        draw_pill_button(engine, model, tab_nt.action, tab_nt.rect, &label, active);
    }

    // Subtle clock + battery between tabs and mode toggle
    let status_x = r.x + 232.0;
    let status_w = (r.right() - 78.0 - status_x).max(40.0);
    let status_str = if model.power.has_battery {
        format!("{}  {}%", model.clock_text, model.power.percent)
    } else {
        model.clock_text.clone()
    };
    draw_text(
        ctx,
        &engine.formats.micro_center,
        &status_str,
        RectF::new(status_x, r.y + 10.0, status_w, 24.0),
        COL_TEXT_MUTED,
    );

    if let Some(mode_btn) = model
        .controls
        .iter()
        .find(|c| c.action == ControlAction::ToggleMode)
    {
        draw_pill_button(
            engine,
            model,
            mode_btn.action,
            mode_btn.rect,
            model.config.mode.label(),
            false,
        );
    }

    // Subtle horizontal divider under header
    if let Some(div) = brush(ctx, rgba(1.0, 1.0, 1.0, 0.08)) {
        unsafe {
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: r.x + 14.0,
                    y: r.y + 40.0,
                },
                D2D_POINT_2F {
                    x: r.right() - 14.0,
                    y: r.y + 40.0,
                },
                &div,
                1.0,
                None,
            );
        }
    }

    match model.active_tab {
        ActiveTab::Agent => draw_expanded_agent(engine, model, r),
        ActiveTab::NowPlaying => draw_expanded_media(engine, model, r),
        ActiveTab::Notifications => draw_expanded_notifications(engine, model, r),
    }
}

fn draw_expanded_agent(engine: &RenderEngine, model: &IslandModel, r: RectF) {
    let ctx = &engine.d2d_ctx;

    // Seamless Pixel Dragon directly on obsidian surface (no box/border; still clickable to pet!)
    if let Some(stage) = model
        .controls
        .iter()
        .find(|c| c.action == ControlAction::PetDragon)
    {
        draw_focus_ring_if_needed(ctx, model, stage.action, stage.rect, 12.0);

        // Large razor-sharp nearest-neighbor right-facing dragon (72x63 DIP) seamlessly blending into NotchWin
        let dr = RectF::new(
            stage.rect.x + (stage.rect.w - 72.0) * 0.5,
            stage.rect.y + 6.0,
            72.0,
            63.0,
        );
        engine.dragon_atlas.draw(
            ctx,
            &model.dragon,
            model.agent.phase,
            model.reduced_motion,
            d2d_rect(dr),
        );
    }

    // Right: Live Antigravity Status Metadata
    let tx = r.x + 110.0;
    let tw = (r.right() - 16.0 - tx).max(120.0);

    let (headline, accent) = if model.dragon.is_petting() {
        ("Dragon says hi!", COL_ACCENT_PINK)
    } else {
        match model.agent.phase {
            AgentPhase::Offline => ("Antigravity Offline", COL_TEXT_SECONDARY),
            AgentPhase::Idle => {
                if model.dragon.is_sleepy(model.agent.phase) {
                    ("Antigravity · Sleepy", COL_TEXT_SECONDARY)
                } else {
                    ("Antigravity Ready", COL_ACCENT_BLUE)
                }
            }
            AgentPhase::Thinking => ("Antigravity Thinking...", COL_ACCENT_BLUE),
            AgentPhase::ToolRunning => (model.agent.action_label.as_str(), COL_ACCENT_PINK),
            AgentPhase::WaitingQuestion => ("Question for you", COL_ACCENT_AMBER),
            AgentPhase::WaitingApproval => ("Plan ready to proceed", COL_ACCENT_BLUE),
            AgentPhase::Done => ("Antigravity Finished", COL_ACCENT_GREEN),
            AgentPhase::Error => ("Tool / Turn Alert", COL_ACCENT_AMBER),
        }
    };

    draw_text(
        ctx,
        &engine.formats.title,
        headline,
        RectF::new(tx, r.y + 48.0, tw, 22.0),
        accent,
    );

    let meta = if !model.agent.app_running {
        "Launch Antigravity to wake mascot".to_string()
    } else if model.agent.stop_requested {
        "Stopping current agent turn...".to_string()
    } else if model.agent.step_idx > 0 && !model.agent.model_name.is_empty() {
        format!("Step {} · {}", model.agent.step_idx, model.agent.model_name)
    } else if !model.agent.model_name.is_empty() {
        format!("Connected · {}", model.agent.model_name)
    } else {
        "Connected · click dragon to pet".to_string()
    };
    draw_text(
        ctx,
        &engine.formats.subtitle,
        &meta,
        RectF::new(tx, r.y + 72.0, tw, 18.0),
        COL_TEXT_SECONDARY,
    );

    let detail_line = if !model.agent.question_text.is_empty() {
        model.agent.question_text.clone()
    } else if !model.agent.last_prompt.is_empty() {
        model.agent.last_prompt.clone()
    } else {
        "Waiting for next prompt in Antigravity".to_string()
    };
    draw_text(
        ctx,
        &engine.formats.micro,
        &detail_line,
        RectF::new(tx, r.y + 94.0, tw, 18.0),
        COL_TEXT_MUTED,
    );

    // Bottom real controls: Open Antigravity + contextual Apply (verification only) or Pause/Stop (working only)
    if let Some(open_btn) = model
        .controls
        .iter()
        .find(|c| c.action == ControlAction::AgentOpen)
    {
        if open_btn.disabled {
            let rr = D2D1_ROUNDED_RECT {
                rect: d2d_rect(open_btn.rect),
                radiusX: 9.0,
                radiusY: 9.0,
            };
            if let Some(b) = brush(ctx, rgba(1.0, 1.0, 1.0, 0.04)) {
                unsafe { ctx.FillRoundedRectangle(&rr, &b) };
            }
            draw_text(
                ctx,
                &engine.formats.caption_center,
                "Open Antigravity",
                open_btn.rect,
                COL_TEXT_MUTED,
            );
        } else {
            draw_action_button(engine, model, open_btn.action, open_btn.rect, "Open Antigravity");
        }
    }

    if let Some(proc_btn) = model
        .controls
        .iter()
        .find(|c| c.action == ControlAction::AgentProceed)
    {
        let col = if proc_btn.disabled {
            COL_TEXT_MUTED
        } else {
            COL_ACCENT_GREEN
        };
        draw_tinted_icon_button(ctx, model, proc_btn.action, proc_btn.rect, 9.0, col, proc_btn.disabled);
        draw_proceed_icon(ctx, proc_btn.rect, col);
    }

    if let Some(stop_btn) = model
        .controls
        .iter()
        .find(|c| c.action == ControlAction::AgentStop)
    {
        let col = if stop_btn.disabled {
            COL_TEXT_MUTED
        } else {
            COL_ACCENT_RED
        };
        draw_tinted_icon_button(ctx, model, stop_btn.action, stop_btn.rect, 9.0, col, stop_btn.disabled);
        draw_stop_icon(ctx, stop_btn.rect, col);
    }
}

fn draw_expanded_media(engine: &RenderEngine, model: &IslandModel, r: RectF) {
    let ctx = &engine.d2d_ctx;

    match &model.media.status {
        MediaStatus::Connecting => {
            draw_text(
                ctx,
                &engine.formats.title,
                "Connecting to media session...",
                RectF::new(r.x + 20.0, r.y + 72.0, r.w - 40.0, 22.0),
                COL_TEXT_PRIMARY,
            );
            draw_text(
                ctx,
                &engine.formats.subtitle,
                "Listening for active Windows media controls.",
                RectF::new(r.x + 20.0, r.y + 98.0, r.w - 40.0, 20.0),
                COL_TEXT_SECONDARY,
            );
        }
        MediaStatus::Error(err) => {
            draw_text(
                ctx,
                &engine.formats.title,
                "Media service unavailable",
                RectF::new(r.x + 18.0, r.y + 56.0, r.w - 36.0, 22.0),
                COL_ACCENT_RED,
            );
            draw_text(
                ctx,
                &engine.formats.subtitle,
                err,
                RectF::new(r.x + 18.0, r.y + 82.0, r.w - 36.0, 20.0),
                COL_TEXT_SECONDARY,
            );
            if let Some(btn) = model
                .controls
                .iter()
                .find(|c| c.action == ControlAction::MediaRetry)
            {
                draw_action_button(engine, model, btn.action, btn.rect, "Retry connection");
            }
        }
        MediaStatus::Playing | MediaStatus::Paused if model.media.is_active() => {
            // Album Art (64x64 rounded square on left)
            let art = RectF::new(r.x + 18.0, r.y + 52.0, 64.0, 64.0);
            draw_album_art(engine, art, 12.0);

            // Track Metadata
            let tx = art.right() + 14.0;
            let tw = (r.right() - 18.0 - tx).max(120.0);
            draw_text(
                ctx,
                &engine.formats.title,
                &model.media.title,
                RectF::new(tx, r.y + 52.0, tw, 22.0),
                COL_TEXT_PRIMARY,
            );
            let sub = if model.media.artist.is_empty() {
                model.media.app_name.clone()
            } else {
                format!("{}  ·  {}", model.media.artist, model.media.app_name)
            };
            draw_text(
                ctx,
                &engine.formats.subtitle,
                &sub,
                RectF::new(tx, r.y + 74.0, tw, 18.0),
                COL_TEXT_SECONDARY,
            );

            // Progress Bar + Elapsed/Duration timestamps
            let dur = model.media.duration_secs;
            let pos = model.media.current_position_secs();
            let frac = if dur > 0.0 {
                (pos / dur).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            draw_capsule_bar(
                ctx,
                RectF::new(tx, r.y + 100.0, tw, 4.5),
                frac,
                COL_TEXT_PRIMARY,
            );
            if dur > 0.0 {
                draw_text(
                    ctx,
                    &engine.formats.micro,
                    &format_mmss(pos),
                    RectF::new(tx, r.y + 107.0, 46.0, 14.0),
                    COL_TEXT_MUTED,
                );
                draw_text(
                    ctx,
                    &engine.formats.caption_right,
                    &format_mmss(dur),
                    RectF::new(tx + tw - 48.0, r.y + 107.0, 48.0, 14.0),
                    COL_TEXT_MUTED,
                );
            }

            // Bottom transport controls
            if let Some(btn) = model
                .controls
                .iter()
                .find(|c| c.action == ControlAction::VolumeMute)
            {
                draw_icon_button_bg(ctx, model, btn.action, btn.rect, 10.0);
                let col = if model.volume_muted {
                    COL_ACCENT_RED
                } else {
                    COL_TEXT_SECONDARY
                };
                draw_speaker_icon(
                    &engine.d2d_factory,
                    ctx,
                    btn.rect.x + 8.0,
                    btn.rect.y + 9.0,
                    model.volume_level,
                    model.volume_muted,
                    col,
                );
            }

            if let Some(btn) = model
                .controls
                .iter()
                .find(|c| c.action == ControlAction::MediaPrev)
            {
                draw_icon_button_bg(ctx, model, btn.action, btn.rect, 10.0);
                draw_skip_icon(ctx, btn.rect, false, COL_TEXT_PRIMARY);
            }

            if let Some(btn) = model
                .controls
                .iter()
                .find(|c| c.action == ControlAction::MediaPlayPause)
            {
                let hovered = model.hovered_control == Some(btn.action);
                let pressed = model.pressed_control == Some(btn.action);
                let bg = if pressed {
                    rgba(0.82, 0.82, 0.86, 1.0)
                } else if hovered {
                    rgba(0.92, 0.92, 0.95, 1.0)
                } else {
                    COL_TEXT_PRIMARY
                };
                let rr = D2D1_ROUNDED_RECT {
                    rect: d2d_rect(btn.rect),
                    radiusX: 18.0,
                    radiusY: 18.0,
                };
                if let Some(b) = brush(ctx, bg) {
                    unsafe { ctx.FillRoundedRectangle(&rr, &b) };
                }
                draw_focus_ring_if_needed(ctx, model, btn.action, btn.rect, 18.0);
                draw_play_pause_icon(
                    ctx,
                    btn.rect,
                    model.media.status == MediaStatus::Playing,
                    COL_SHELL,
                );
            }

            if let Some(btn) = model
                .controls
                .iter()
                .find(|c| c.action == ControlAction::MediaNext)
            {
                draw_icon_button_bg(ctx, model, btn.action, btn.rect, 10.0);
                draw_skip_icon(ctx, btn.rect, true, COL_TEXT_PRIMARY);
            }

            // Bottom-right live 8-bar spectrum visualizer
            draw_spectrum_bars(
                ctx,
                RectF::new(r.right() - 74.0, r.bottom() - 37.0, 56.0, 20.0),
                &model.smooth_spectrum,
                model.media.status == MediaStatus::Playing,
                COL_ACCENT_GREEN,
            );
        }
        _ => {
            // Clean, honest Empty State + working System Volume Slider & Test Alert button
            let icon_box = RectF::new(r.x + 18.0, r.y + 54.0, 44.0, 44.0);
            let rr = D2D1_ROUNDED_RECT {
                rect: d2d_rect(icon_box),
                radiusX: 11.0,
                radiusY: 11.0,
            };
            if let Some(b) = brush(ctx, COL_SURFACE_SUBTLE) {
                unsafe { ctx.FillRoundedRectangle(&rr, &b) };
            }
            draw_music_placeholder_icon(ctx, icon_box, COL_TEXT_SECONDARY);

            draw_text(
                ctx,
                &engine.formats.title,
                "No media playing",
                RectF::new(r.x + 74.0, r.y + 54.0, r.w - 92.0, 22.0),
                COL_TEXT_PRIMARY,
            );
            draw_text(
                ctx,
                &engine.formats.subtitle,
                "Play audio in Spotify, YouTube, or any app",
                RectF::new(r.x + 74.0, r.y + 77.0, r.w - 92.0, 18.0),
                COL_TEXT_SECONDARY,
            );

            // Real working bottom row: Mute + Interactive Volume Slider + Test Alert
            if let Some(btn) = model
                .controls
                .iter()
                .find(|c| c.action == ControlAction::VolumeMute)
            {
                draw_icon_button_bg(ctx, model, btn.action, btn.rect, 9.0);
                let col = if model.volume_muted {
                    COL_ACCENT_RED
                } else {
                    COL_TEXT_PRIMARY
                };
                draw_speaker_icon(
                    &engine.d2d_factory,
                    ctx,
                    btn.rect.x + 7.0,
                    btn.rect.y + 8.0,
                    model.volume_level,
                    model.volume_muted,
                    col,
                );
            }

            if let Some(slider) = model
                .controls
                .iter()
                .find(|c| c.action == ControlAction::VolumeSlider)
            {
                let sr = slider.rect;
                let cy = sr.y + sr.h * 0.5;
                let track = RectF::new(sr.x, cy - 3.0, sr.w, 6.0);
                let val = if model.volume_muted {
                    0.0
                } else {
                    model.volume_level
                };
                draw_capsule_bar(ctx, track, val, COL_TEXT_PRIMARY);
                // Slider thumb
                let thumb_x = sr.x + sr.w * val;
                if let Some(tb) = brush(ctx, COL_TEXT_PRIMARY) {
                    unsafe {
                        ctx.FillEllipse(
                            &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: thumb_x, y: cy },
                                radiusX: 5.5,
                                radiusY: 5.5,
                            },
                            &tb,
                        );
                    }
                }
                draw_focus_ring_if_needed(ctx, model, slider.action, sr, 8.0);
            }

            if let Some(btn) = model
                .controls
                .iter()
                .find(|c| c.action == ControlAction::SendTestNotif)
            {
                draw_action_button(engine, model, btn.action, btn.rect, "Test Notification");
            }
        }
    }
}

fn draw_expanded_notifications(engine: &RenderEngine, model: &IslandModel, r: RectF) {
    let ctx = &engine.d2d_ctx;

    if model.notifications.is_empty() {
        draw_text(
            ctx,
            &engine.formats.caption_center,
            "All caught up",
            RectF::new(r.x + 20.0, r.y + 58.0, r.w - 40.0, 22.0),
            COL_TEXT_PRIMARY,
        );
        draw_text(
            ctx,
            &engine.formats.micro_center,
            "Windows notifications and audio device alerts appear here.",
            RectF::new(r.x + 20.0, r.y + 82.0, r.w - 40.0, 18.0),
            COL_TEXT_SECONDARY,
        );
        if let Some(btn) = model
            .controls
            .iter()
            .find(|c| c.action == ControlAction::SendTestNotif)
        {
            draw_action_button(engine, model, btn.action, btn.rect, "Send Sample Alert");
        }
        return;
    }

    let visible = model.notifications.len().min(3);
    let start_y = r.y + 46.0;
    for i in 0..visible {
        let item = &model.notifications[i];
        let row = RectF::new(r.x + 14.0, start_y + (i as f32) * 44.0, r.w - 28.0, 38.0);
        draw_notification_row(engine, model, item, row);
    }

    if let Some(clear_btn) = model
        .controls
        .iter()
        .find(|c| c.action == ControlAction::ClearAllNotifs)
    {
        draw_icon_button_bg(ctx, model, clear_btn.action, clear_btn.rect, 6.0);
        draw_text(
            ctx,
            &engine.formats.micro_center,
            "Clear all",
            clear_btn.rect,
            COL_TEXT_SECONDARY,
        );
    }
}

fn draw_notification_row(
    engine: &RenderEngine,
    model: &IslandModel,
    item: &NotificationItem,
    row: RectF,
) {
    let ctx = &engine.d2d_ctx;
    let rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(row),
        radiusX: 10.0,
        radiusY: 10.0,
    };
    if let Some(b) = brush(ctx, COL_SURFACE_SUBTLE) {
        unsafe { ctx.FillRoundedRectangle(&rr, &b) };
    }

    let accent = notif_accent(item.kind);
    if let Some(b) = brush(ctx, accent) {
        unsafe {
            ctx.FillEllipse(
                &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: row.x + 12.0,
                        y: row.y + row.h * 0.5,
                    },
                    radiusX: 3.5,
                    radiusY: 3.5,
                },
                &b,
            );
        }
    }

    let age_secs = item.received_at.elapsed().as_secs();
    let age_str = if age_secs < 60 {
        "now".to_string()
    } else {
        format!("{}m", age_secs / 60)
    };
    let head = format!("{}  ·  {}", item.title, age_str);
    draw_text(
        ctx,
        &engine.formats.caption,
        &head,
        RectF::new(row.x + 24.0, row.y + 3.0, row.w - 58.0, 17.0),
        COL_TEXT_PRIMARY,
    );
    let sub = if item.body.is_empty() {
        item.app_name.clone()
    } else {
        format!("{}: {}", item.app_name, item.body)
    };
    draw_text(
        ctx,
        &engine.formats.micro,
        &sub,
        RectF::new(row.x + 24.0, row.y + 19.0, row.w - 58.0, 15.0),
        COL_TEXT_SECONDARY,
    );

    let dismiss_act = ControlAction::DismissNotif(item.id);
    if let Some(btn) = model.controls.iter().find(|c| c.action == dismiss_act) {
        draw_icon_button_bg(ctx, model, btn.action, btn.rect, 8.0);
        draw_close_x(ctx, btn.rect, COL_TEXT_SECONDARY);
    }
}

fn draw_album_art(engine: &RenderEngine, rect: RectF, radius: f32) {
    let ctx = &engine.d2d_ctx;
    let rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(rect),
        radiusX: radius,
        radiusY: radius,
    };

    if let Some(ref bmp) = engine.cached_art_bitmap {
        if let Ok(clip_geom) = unsafe { engine.d2d_factory.CreateRoundedRectangleGeometry(&rr) } {
            let geom: ID2D1Geometry = clip_geom.cast().expect("rr to geom");
            let lp = D2D1_LAYER_PARAMETERS1 {
                contentBounds: d2d_rect(rect),
                geometricMask: std::mem::ManuallyDrop::new(Some(geom)),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2 {
            M11: 1.0,
            M12: 0.0,
            M21: 0.0,
            M22: 1.0,
            M31: 0.0,
            M32: 0.0,
        },
                opacity: 1.0,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            };
            unsafe {
                ctx.PushLayer(&lp, None);
                ctx.DrawBitmap(
                    bmp,
                    Some(&d2d_rect(rect)),
                    1.0,
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    None,
                    None,
                );
                ctx.PopLayer();
                let mut lp_drop = lp;
                std::mem::ManuallyDrop::drop(&mut lp_drop.geometricMask);
            }
        }
    } else {
        if let Some(bg) = brush(ctx, rgba(0.14, 0.14, 0.17, 1.0)) {
            unsafe { ctx.FillRoundedRectangle(&rr, &bg) };
        }
        draw_music_placeholder_icon(ctx, rect, COL_TEXT_SECONDARY);
    }

    if let Some(border) = brush(ctx, rgba(1.0, 1.0, 1.0, 0.14)) {
        unsafe { ctx.DrawRoundedRectangle(&rr, &border, 0.8, None) };
    }
}

fn draw_pill_button(
    engine: &RenderEngine,
    model: &IslandModel,
    action: ControlAction,
    rect: RectF,
    label: &str,
    active: bool,
) {
    let ctx = &engine.d2d_ctx;
    let hovered = model.hovered_control == Some(action);
    let pressed = model.pressed_control == Some(action);

    let bg = if pressed {
        COL_SURFACE_PRESSED
    } else if active {
        rgba(1.0, 1.0, 1.0, 0.14)
    } else if hovered {
        COL_SURFACE_HOVER
    } else {
        rgba(0.0, 0.0, 0.0, 0.0)
    };

    let rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(rect),
        radiusX: 8.0,
        radiusY: 8.0,
    };
    if bg.a > 0.0 {
        if let Some(b) = brush(ctx, bg) {
            unsafe { ctx.FillRoundedRectangle(&rr, &b) };
        }
    }
    draw_focus_ring_if_needed(ctx, model, action, rect, 8.0);
    draw_text(
        ctx,
        &engine.formats.caption_center,
        label,
        rect,
        if active || hovered {
            COL_TEXT_PRIMARY
        } else {
            COL_TEXT_SECONDARY
        },
    );
}

fn draw_action_button(
    engine: &RenderEngine,
    model: &IslandModel,
    action: ControlAction,
    rect: RectF,
    label: &str,
) {
    let ctx = &engine.d2d_ctx;
    let hovered = model.hovered_control == Some(action);
    let pressed = model.pressed_control == Some(action);
    let bg = if pressed {
        COL_SURFACE_PRESSED
    } else if hovered {
        rgba(1.0, 1.0, 1.0, 0.16)
    } else {
        COL_SURFACE_SUBTLE
    };
    let rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(rect),
        radiusX: 9.0,
        radiusY: 9.0,
    };
    if let Some(b) = brush(ctx, bg) {
        unsafe { ctx.FillRoundedRectangle(&rr, &b) };
    }
    if let Some(border) = brush(ctx, rgba(1.0, 1.0, 1.0, 0.14)) {
        unsafe { ctx.DrawRoundedRectangle(&rr, &border, 1.0, None) };
    }
    draw_focus_ring_if_needed(ctx, model, action, rect, 9.0);
    draw_text(
        ctx,
        &engine.formats.caption_center,
        label,
        rect,
        COL_TEXT_PRIMARY,
    );
}

fn draw_tinted_icon_button(
    ctx: &ID2D1DeviceContext,
    model: &IslandModel,
    action: ControlAction,
    rect: RectF,
    radius: f32,
    tint: D2D1_COLOR_F,
    disabled: bool,
) {
    let hovered = !disabled && model.hovered_control == Some(action);
    let pressed = !disabled && model.pressed_control == Some(action);
    let bg = if disabled {
        rgba(1.0, 1.0, 1.0, 0.04)
    } else if pressed {
        with_alpha(tint, 0.34)
    } else if hovered {
        with_alpha(tint, 0.24)
    } else {
        with_alpha(tint, 0.14)
    };
    let rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(rect),
        radiusX: radius,
        radiusY: radius,
    };
    if let Some(b) = brush(ctx, bg) {
        unsafe { ctx.FillRoundedRectangle(&rr, &b) };
    }
    if !disabled {
        if let Some(border) = brush(ctx, with_alpha(tint, if hovered { 0.55 } else { 0.28 })) {
            unsafe { ctx.DrawRoundedRectangle(&rr, &border, 1.0, None) };
        }
        draw_focus_ring_if_needed(ctx, model, action, rect, radius);
    }
}

/// Crisp geometric Play / Proceed execute arrow icon (no text).
fn draw_proceed_icon(ctx: &ID2D1DeviceContext, rect: RectF, col: D2D1_COLOR_F) {
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let Some(b) = brush(ctx, col) else { return };
    unsafe {
        if let Ok(factory) = ctx.GetFactory() {
            if let Ok(geom) = factory.CreatePathGeometry() {
                if let Ok(sink) = geom.Open() {
                    sink.BeginFigure(
                        D2D_POINT_2F {
                            x: cx - 3.6,
                            y: cy - 5.6,
                        },
                        D2D1_FIGURE_BEGIN_FILLED,
                    );
                    sink.AddLine(D2D_POINT_2F {
                        x: cx + 5.6,
                        y: cy,
                    });
                    sink.AddLine(D2D_POINT_2F {
                        x: cx - 3.6,
                        y: cy + 5.6,
                    });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    if sink.Close().is_ok() {
                        ctx.FillGeometry(&geom, &b, None);
                    }
                }
            }
        }
    }
}

/// Crisp geometric rounded-square Stop icon (no text).
fn draw_stop_icon(ctx: &ID2D1DeviceContext, rect: RectF, col: D2D1_COLOR_F) {
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let size = 9.2;
    let rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(RectF::new(cx - size * 0.5, cy - size * 0.5, size, size)),
        radiusX: 2.2,
        radiusY: 2.2,
    };
    if let Some(b) = brush(ctx, col) {
        unsafe { ctx.FillRoundedRectangle(&rr, &b) };
    }
}

fn draw_icon_button_bg(
    ctx: &ID2D1DeviceContext,
    model: &IslandModel,
    action: ControlAction,
    rect: RectF,
    radius: f32,
) {
    let hovered = model.hovered_control == Some(action);
    let pressed = model.pressed_control == Some(action);
    let bg = if pressed {
        COL_SURFACE_PRESSED
    } else if hovered {
        COL_SURFACE_HOVER
    } else {
        rgba(0.0, 0.0, 0.0, 0.0)
    };
    if bg.a > 0.0 {
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(rect),
            radiusX: radius,
            radiusY: radius,
        };
        if let Some(b) = brush(ctx, bg) {
            unsafe { ctx.FillRoundedRectangle(&rr, &b) };
        }
    }
    draw_focus_ring_if_needed(ctx, model, action, rect, radius);
}

fn draw_focus_ring_if_needed(
    ctx: &ID2D1DeviceContext,
    model: &IslandModel,
    action: ControlAction,
    rect: RectF,
    radius: f32,
) {
    if model.focused_action() == Some(action) {
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(rect.inflated(1.5, 1.5)),
            radiusX: radius + 1.5,
            radiusY: radius + 1.5,
        };
        if let Some(b) = brush(ctx, COL_FOCUS_RING) {
            unsafe { ctx.DrawRoundedRectangle(&rr, &b, 2.0, None) };
        }
    }
}

fn draw_capsule_bar(ctx: &ID2D1DeviceContext, rect: RectF, fraction: f32, fill_col: D2D1_COLOR_F) {
    let rad = rect.h * 0.5;
    let track_rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(rect),
        radiusX: rad,
        radiusY: rad,
    };
    if let Some(tb) = brush(ctx, COL_TRACK) {
        unsafe { ctx.FillRoundedRectangle(&track_rr, &tb) };
    }
    let fill_w = (rect.w * fraction.clamp(0.0, 1.0)).max(0.0);
    if fill_w >= 2.0 {
        let fill_rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(RectF::new(rect.x, rect.y, fill_w.max(rect.h), rect.h)),
            radiusX: rad,
            radiusY: rad,
        };
        if let Some(fb) = brush(ctx, fill_col) {
            unsafe { ctx.FillRoundedRectangle(&fill_rr, &fb) };
        }
    }
}

fn draw_spectrum_bars(
    ctx: &ID2D1DeviceContext,
    rect: RectF,
    bands: &[f32],
    active: bool,
    accent: D2D1_COLOR_F,
) {
    let count = bands.len().max(1);
    let gap = 3.0;
    let bar_w = ((rect.w - gap * (count as f32 - 1.0)) / count as f32).clamp(2.5, 4.5);
    let total_w = bar_w * count as f32 + gap * (count as f32 - 1.0);
    let start_x = rect.x + (rect.w - total_w) * 0.5;
    let cy = rect.y + rect.h * 0.5;

    for (i, &amp) in bands.iter().enumerate() {
        let x = start_x + (i as f32) * (bar_w + gap);
        let h = if active {
            (rect.h * (0.20 + amp * 0.80)).clamp(3.0, rect.h)
        } else {
            3.0
        };
        let col = if active {
            with_alpha(accent, 0.55 + amp * 0.45)
        } else {
            rgba(1.0, 1.0, 1.0, 0.28)
        };
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(RectF::new(x, cy - h * 0.5, bar_w, h)),
            radiusX: bar_w * 0.5,
            radiusY: bar_w * 0.5,
        };
        if let Some(b) = brush(ctx, col) {
            unsafe { ctx.FillRoundedRectangle(&rr, &b) };
        }
    }
}

// --- Crisp Geometric Vector Icons (zero external image files) ---

fn draw_battery_icon(
    ctx: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    percent: u8,
    charging: bool,
) {
    let body = RectF::new(x, y, 20.0, 11.0);
    let rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(body),
        radiusX: 2.8,
        radiusY: 2.8,
    };
    if let Some(stroke) = brush(ctx, COL_TEXT_SECONDARY) {
        unsafe {
            ctx.DrawRoundedRectangle(&rr, &stroke, 1.1, None);
            // Positive battery terminal nub
            let nub = d2d_rect(RectF::new(x + 21.0, y + 3.2, 2.0, 4.6));
            ctx.FillRectangle(&nub, &stroke);
        }
    }

    let fill_col = if charging {
        COL_ACCENT_GREEN
    } else if percent <= 20 {
        COL_ACCENT_RED
    } else {
        COL_TEXT_PRIMARY
    };
    let fill_w = (16.0 * (percent as f32 / 100.0)).clamp(1.5, 16.0);
    let fill_rr = D2D1_ROUNDED_RECT {
        rect: d2d_rect(RectF::new(x + 2.0, y + 2.0, fill_w, 7.0)),
        radiusX: 1.5,
        radiusY: 1.5,
    };
    if let Some(fb) = brush(ctx, fill_col) {
        unsafe { ctx.FillRoundedRectangle(&fill_rr, &fb) };
    }
}

fn draw_close_x(ctx: &ID2D1DeviceContext, rect: RectF, col: D2D1_COLOR_F) {
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let d = 4.2;
    if let Some(b) = brush(ctx, col) {
        unsafe {
            ctx.DrawLine(
                D2D_POINT_2F { x: cx - d, y: cy - d },
                D2D_POINT_2F { x: cx + d, y: cy + d },
                &b,
                1.6,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: cx + d, y: cy - d },
                D2D_POINT_2F { x: cx - d, y: cy + d },
                &b,
                1.6,
                None,
            );
        }
    }
}

fn draw_play_pause_icon(
    ctx: &ID2D1DeviceContext,
    rect: RectF,
    is_playing: bool,
    col: D2D1_COLOR_F,
) {
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let Some(b) = brush(ctx, col) else { return };
    if is_playing {
        let bar_l = D2D1_ROUNDED_RECT {
            rect: d2d_rect(RectF::new(cx - 5.2, cy - 6.5, 3.6, 13.0)),
            radiusX: 1.4,
            radiusY: 1.4,
        };
        let bar_r = D2D1_ROUNDED_RECT {
            rect: d2d_rect(RectF::new(cx + 1.6, cy - 6.5, 3.6, 13.0)),
            radiusX: 1.4,
            radiusY: 1.4,
        };
        unsafe {
            ctx.FillRoundedRectangle(&bar_l, &b);
            ctx.FillRoundedRectangle(&bar_r, &b);
        }
    } else {
        // Right-pointing play triangle (slightly shifted right for optical balance)
        unsafe {
            if let Ok(factory) = ctx.GetFactory() {
                if let Ok(geom) = factory.CreatePathGeometry() {
                    if let Ok(sink) = geom.Open() {
                        sink.BeginFigure(
                            D2D_POINT_2F {
                                x: cx - 4.0,
                                y: cy - 6.8,
                            },
                            D2D1_FIGURE_BEGIN_FILLED,
                        );
                        sink.AddLine(D2D_POINT_2F {
                            x: cx + 6.8,
                            y: cy,
                        });
                        sink.AddLine(D2D_POINT_2F {
                            x: cx - 4.0,
                            y: cy + 6.8,
                        });
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        if sink.Close().is_ok() {
                            ctx.FillGeometry(&geom, &b, None);
                        }
                    }
                }
            }
        }
    }
}

fn draw_skip_icon(ctx: &ID2D1DeviceContext, rect: RectF, forward: bool, col: D2D1_COLOR_F) {
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let dir = if forward { 1.0 } else { -1.0 };
    let Some(b) = brush(ctx, col) else { return };

    unsafe {
        if let Ok(factory) = ctx.GetFactory() {
            if let Ok(geom) = factory.CreatePathGeometry() {
                if let Ok(sink) = geom.Open() {
                    sink.BeginFigure(
                        D2D_POINT_2F {
                            x: cx - 5.5 * dir,
                            y: cy - 5.2,
                        },
                        D2D1_FIGURE_BEGIN_FILLED,
                    );
                    sink.AddLine(D2D_POINT_2F {
                        x: cx + 2.5 * dir,
                        y: cy,
                    });
                    sink.AddLine(D2D_POINT_2F {
                        x: cx - 5.5 * dir,
                        y: cy + 5.2,
                    });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    if sink.Close().is_ok() {
                        ctx.FillGeometry(&geom, &b, None);
                    }
                }
            }
        }
        let bar_x = if forward { cx + 3.5 } else { cx - 5.8 };
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(RectF::new(bar_x, cy - 5.2, 2.3, 10.4)),
            radiusX: 1.0,
            radiusY: 1.0,
        };
        ctx.FillRoundedRectangle(&rr, &b);
    }
}

fn draw_speaker_icon(
    factory: &ID2D1Factory1,
    ctx: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    level: f32,
    muted: bool,
    col: D2D1_COLOR_F,
) {
    let Some(b) = brush(ctx, col) else { return };
    unsafe {
        if let Ok(geom) = factory.CreatePathGeometry() {
            if let Ok(sink) = geom.Open() {
                sink.BeginFigure(
                    D2D_POINT_2F { x, y: y + 4.5 },
                    D2D1_FIGURE_BEGIN_FILLED,
                );
                sink.AddLine(D2D_POINT_2F {
                    x: x + 3.5,
                    y: y + 4.5,
                });
                sink.AddLine(D2D_POINT_2F {
                    x: x + 8.0,
                    y: y + 1.0,
                });
                sink.AddLine(D2D_POINT_2F {
                    x: x + 8.0,
                    y: y + 13.0,
                });
                sink.AddLine(D2D_POINT_2F {
                    x: x + 3.5,
                    y: y + 9.5,
                });
                sink.AddLine(D2D_POINT_2F { x, y: y + 9.5 });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                if sink.Close().is_ok() {
                    ctx.FillGeometry(&geom, &b, None);
                }
            }
        }

        if muted || level <= 0.01 {
            // Crisp X next to speaker
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: x + 10.5,
                    y: y + 4.5,
                },
                D2D_POINT_2F {
                    x: x + 15.0,
                    y: y + 9.5,
                },
                &b,
                1.6,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: x + 15.0,
                    y: y + 4.5,
                },
                D2D_POINT_2F {
                    x: x + 10.5,
                    y: y + 9.5,
                },
                &b,
                1.6,
                None,
            );
        } else {
            let stroke_style: Option<ID2D1StrokeStyle> = factory
                .CreateStrokeStyle(
                    &D2D1_STROKE_STYLE_PROPERTIES1 {
                        startCap: D2D1_CAP_STYLE_ROUND,
                        endCap: D2D1_CAP_STYLE_ROUND,
                        lineJoin: D2D1_LINE_JOIN_ROUND,
                        ..Default::default()
                    },
                    None,
                )
                .ok()
                .map(Into::into);
            // Wave 1
            draw_arc_wave(factory, ctx, x + 8.5, y + 7.0, 3.2, &b, stroke_style.as_ref());
            // Wave 2 if volume > 45%
            if level > 0.45 {
                draw_arc_wave(factory, ctx, x + 8.5, y + 7.0, 6.0, &b, stroke_style.as_ref());
            }
        }
    }
}

fn draw_arc_wave(
    factory: &ID2D1Factory1,
    ctx: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    r: f32,
    b: &ID2D1SolidColorBrush,
    style: Option<&windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle>,
) {
    let angle = PI * 0.28;
    let p0 = D2D_POINT_2F {
        x: cx + r * angle.cos(),
        y: cy - r * angle.sin(),
    };
    let p1 = D2D_POINT_2F {
        x: cx + r * angle.cos(),
        y: cy + r * angle.sin(),
    };
    unsafe {
        if let Ok(geom) = factory.CreatePathGeometry() {
            if let Ok(sink) = geom.Open() {
                sink.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: p1,
                    size: D2D_SIZE_F {
                        width: r,
                        height: r,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                if sink.Close().is_ok() {
                    ctx.DrawGeometry(&geom, b, 1.5, style);
                }
            }
        }
    }
}

fn draw_music_placeholder_icon(ctx: &ID2D1DeviceContext, rect: RectF, col: D2D1_COLOR_F) {
    // 3 geometric equalizer pillars (clean, zero generic sparkle/robot slop)
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let scale = (rect.w / 40.0).clamp(0.45, 1.2);
    let bars = [(-6.0, 9.0), (0.0, 15.0), (6.0, 11.0)];
    if let Some(b) = brush(ctx, col) {
        for (dx, h) in bars {
            let bw = 3.0 * scale;
            let bh = h * scale;
            let rr = D2D1_ROUNDED_RECT {
                rect: d2d_rect(RectF::new(
                    cx + dx * scale - bw * 0.5,
                    cy - bh * 0.5,
                    bw,
                    bh,
                )),
                radiusX: bw * 0.5,
                radiusY: bw * 0.5,
            };
            unsafe { ctx.FillRoundedRectangle(&rr, &b) };
        }
    }
}

fn notif_accent(kind: NotificationKind) -> D2D1_COLOR_F {
    match kind {
        NotificationKind::AppToast => COL_ACCENT_BLUE,
        NotificationKind::AudioDevice => COL_ACCENT_GREEN,
        NotificationKind::Power => COL_ACCENT_AMBER,
        NotificationKind::System => COL_TEXT_PRIMARY,
    }
}

fn draw_notif_icon(
    factory: &ID2D1Factory1,
    ctx: &ID2D1DeviceContext,
    rect: RectF,
    kind: NotificationKind,
    col: D2D1_COLOR_F,
) {
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let Some(b) = brush(ctx, col) else { return };

    unsafe {
        match kind {
            NotificationKind::AudioDevice => {
                // Minimal headphones arch + earcups
                if let Ok(geom) = factory.CreatePathGeometry() {
                    if let Ok(sink) = geom.Open() {
                        sink.BeginFigure(
                            D2D_POINT_2F {
                                x: cx - 7.5,
                                y: cy + 2.0,
                            },
                            D2D1_FIGURE_BEGIN_HOLLOW,
                        );
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: D2D_POINT_2F {
                                x: cx + 7.5,
                                y: cy + 2.0,
                            },
                            size: D2D_SIZE_F {
                                width: 7.5,
                                height: 8.0,
                            },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        if sink.Close().is_ok() {
                            ctx.DrawGeometry(&geom, &b, 1.8, None);
                        }
                    }
                }
                for dx in [-8.0f32, 4.5f32] {
                    let cup = D2D1_ROUNDED_RECT {
                        rect: d2d_rect(RectF::new(cx + dx, cy + 0.5, 3.5, 7.0)),
                        radiusX: 1.6,
                        radiusY: 1.6,
                    };
                    ctx.FillRoundedRectangle(&cup, &b);
                }
            }
            NotificationKind::Power => {
                // Geometric bolt
                if let Ok(geom) = factory.CreatePathGeometry() {
                    if let Ok(sink) = geom.Open() {
                        sink.BeginFigure(
                            D2D_POINT_2F {
                                x: cx + 1.0,
                                y: cy - 8.5,
                            },
                            D2D1_FIGURE_BEGIN_FILLED,
                        );
                        sink.AddLine(D2D_POINT_2F {
                            x: cx - 5.5,
                            y: cy + 1.0,
                        });
                        sink.AddLine(D2D_POINT_2F {
                            x: cx - 0.5,
                            y: cy + 1.0,
                        });
                        sink.AddLine(D2D_POINT_2F {
                            x: cx - 1.5,
                            y: cy + 8.5,
                        });
                        sink.AddLine(D2D_POINT_2F {
                            x: cx + 5.5,
                            y: cy - 1.0,
                        });
                        sink.AddLine(D2D_POINT_2F {
                            x: cx + 0.5,
                            y: cy - 1.0,
                        });
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        if sink.Close().is_ok() {
                            ctx.FillGeometry(&geom, &b, None);
                        }
                    }
                }
            }
            _ => {
                // Minimal geometric notification bell
                let dome = D2D1_ROUNDED_RECT {
                    rect: d2d_rect(RectF::new(cx - 5.5, cy - 6.5, 11.0, 10.5)),
                    radiusX: 5.5,
                    radiusY: 5.0,
                };
                ctx.FillRoundedRectangle(&dome, &b);
                let rim = D2D1_ROUNDED_RECT {
                    rect: d2d_rect(RectF::new(cx - 7.5, cy + 2.5, 15.0, 2.5)),
                    radiusX: 1.2,
                    radiusY: 1.2,
                };
                ctx.FillRoundedRectangle(&rim, &b);
                ctx.FillEllipse(
                    &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: cx, y: cy + 6.8 },
                        radiusX: 2.0,
                        radiusY: 2.0,
                    },
                    &b,
                );
            }
        }
    }
}

fn format_mmss(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}
