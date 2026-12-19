use crate::events::AgentPhase;
use crate::render::dragon_data::*;
use std::f32::consts::PI;
use windows::core::Result;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap1, ID2D1DeviceContext, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1,
    D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParticleKind {
    SparkCyan,
    SparkPink,
    SparkGold,
    Heart,
    SleepZ,
}

#[derive(Debug, Clone, Copy)]
pub struct PixelParticle {
    /// Normalized coordinates relative to the dragon sprite box (0.0..1.0).
    pub nx: f32,
    pub ny: f32,
    pub vx: f32,
    pub vy: f32,
    pub life: f32,
    pub max_life: f32,
    pub kind: ParticleKind,
}

pub struct DragonAnimator {
    pub elapsed: f32,
    pub idle_seconds: f32,
    pub pet_timer: f32,
    pub pet_streak: u8,
    pub alert_timer: f32,
    pub cursor_near: bool,
    pub particles: Vec<PixelParticle>,
    spawn_accum: f32,
    rng_state: u32,
}

impl Default for DragonAnimator {
    fn default() -> Self {
        Self {
            elapsed: 0.0,
            idle_seconds: 0.0,
            pet_timer: 0.0,
            pet_streak: 0,
            alert_timer: 0.0,
            cursor_near: false,
            particles: Vec::with_capacity(28),
            spawn_accum: 0.0,
            rng_state: 0xA511_E9B3,
        }
    }
}

impl DragonAnimator {
    fn next_rand(&mut self) -> f32 {
        // Fast deterministic xorshift32 in [0.0, 1.0)
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        (x as f32) / (u32::MAX as f32)
    }

    pub fn trigger_pet(&mut self, reduced_motion: bool) {
        self.idle_seconds = 0.0;
        self.pet_timer = if reduced_motion { 0.7 } else { 1.35 };
        self.pet_streak = self.pet_streak.saturating_add(1).min(5);
        if reduced_motion {
            return;
        }
        // Burst cute pixel hearts & sparkles above the dragon
        let hearts = if self.pet_streak >= 2 { 3 } else { 2 };
        for i in 0..hearts {
            let spread = (i as f32 - (hearts as f32 - 1.0) * 0.5) * 0.22;
            let r1 = self.next_rand();
            let r2 = self.next_rand();
            let r3 = self.next_rand();
            self.push_particle(PixelParticle {
                nx: 0.56 + spread + (r1 - 0.5) * 0.08,
                ny: 0.14,
                vx: spread * 0.55,
                vy: -0.45 - r2 * 0.18,
                life: 0.0,
                max_life: 1.05 + r3 * 0.25,
                kind: ParticleKind::Heart,
            });
        }
        for _ in 0..4 {
            let kind = if self.next_rand() > 0.5 {
                ParticleKind::SparkCyan
            } else {
                ParticleKind::SparkPink
            };
            let r1 = self.next_rand();
            let r2 = self.next_rand();
            let r3 = self.next_rand();
            let r4 = self.next_rand();
            let r5 = self.next_rand();
            self.push_particle(PixelParticle {
                nx: 0.25 + r1 * 0.55,
                ny: 0.20 + r2 * 0.35,
                vx: (r3 - 0.5) * 0.9,
                vy: -0.35 - r4 * 0.45,
                life: 0.0,
                max_life: 0.65 + r5 * 0.25,
                kind,
            });
        }
    }

    pub fn trigger_celebration(&mut self, reduced_motion: bool) {
        self.idle_seconds = 0.0;
        if reduced_motion {
            return;
        }
        let kinds = [
            ParticleKind::SparkCyan,
            ParticleKind::SparkPink,
            ParticleKind::SparkGold,
            ParticleKind::Heart,
        ];
        for i in 0..8 {
            let angle = (i as f32 / 8.0) * PI * 2.0 + self.next_rand() * 0.3;
            let r1 = self.next_rand();
            let r2 = self.next_rand();
            self.push_particle(PixelParticle {
                nx: 0.48,
                ny: 0.30,
                vx: angle.cos() * (0.45 + r1 * 0.35),
                vy: angle.sin() * 0.35 - 0.42,
                life: 0.0,
                max_life: 0.9 + r2 * 0.4,
                kind: kinds[i % kinds.len()],
            });
        }
    }

    pub fn trigger_alert(&mut self) {
        self.idle_seconds = 0.0;
        self.alert_timer = 1.6;
    }

    pub fn wake_up(&mut self) {
        self.idle_seconds = 0.0;
    }

    fn push_particle(&mut self, p: PixelParticle) {
        if self.particles.len() >= 24 {
            self.particles.remove(0);
        }
        self.particles.push(p);
    }

    pub fn is_sleepy(&self, phase: AgentPhase) -> bool {
        phase == AgentPhase::Idle && self.idle_seconds >= 45.0 && self.pet_timer <= 0.0 && !self.cursor_near
    }

    pub fn is_petting(&self) -> bool {
        self.pet_timer > 0.0
    }

    pub fn update(&mut self, dt: f32, phase: AgentPhase, cursor_near: bool, reduced_motion: bool) {
        self.elapsed += dt;
        self.cursor_near = cursor_near;

        if cursor_near || !matches!(phase, AgentPhase::Idle | AgentPhase::Offline) {
            self.idle_seconds = 0.0;
        } else if phase == AgentPhase::Idle {
            self.idle_seconds = (self.idle_seconds + dt).min(300.0);
        }

        if self.pet_timer > 0.0 {
            self.pet_timer = (self.pet_timer - dt).max(0.0);
            if self.pet_timer == 0.0 {
                self.pet_streak = 0;
            }
        }
        if self.alert_timer > 0.0 {
            self.alert_timer = (self.alert_timer - dt).max(0.0);
        }

        // Advance existing particles
        for p in &mut self.particles {
            p.life += dt;
            p.nx += p.vx * dt;
            p.ny += p.vy * dt;
            if p.kind == ParticleKind::Heart || p.kind == ParticleKind::SleepZ {
                // Gentle floating sway
                p.nx += (p.life * 4.5).sin() * 0.08 * dt;
            } else {
                // Slight aerodynamic drag
                p.vx *= 1.0 - (1.8 * dt).min(0.4);
            }
        }
        self.particles.retain(|p| p.life < p.max_life);

        if reduced_motion {
            self.particles.clear();
            return;
        }

        // Spawn contextual living particles
        self.spawn_accum += dt;
        match phase {
            AgentPhase::Thinking | AgentPhase::ToolRunning => {
                let interval = if phase == AgentPhase::ToolRunning {
                    0.12
                } else {
                    0.19
                };
                if self.spawn_accum >= interval {
                    self.spawn_accum = 0.0;
                    // Trailing energy spark behind wingtip & waving tail (left rear for right-facing dragon)
                    let is_pink = self.next_rand() > 0.45;
                    let r1 = self.next_rand();
                    let r2 = self.next_rand();
                    let r3 = self.next_rand();
                    let r4 = self.next_rand();
                    let r5 = self.next_rand();
                    self.push_particle(PixelParticle {
                        nx: 0.06 + r1 * 0.16,
                        ny: 0.45 + r2 * 0.35,
                        vx: -(0.42 + r3 * 0.28),
                        vy: (r4 - 0.5) * 0.22 - 0.08,
                        life: 0.0,
                        max_life: 0.55 + r5 * 0.25,
                        kind: if is_pink {
                            ParticleKind::SparkPink
                        } else {
                            ParticleKind::SparkCyan
                        },
                    });
                    // During tool bursts, emit subtle cyan spark forward from right-facing snout!
                    if phase == AgentPhase::ToolRunning && self.next_rand() > 0.55 {
                        let s1 = self.next_rand();
                        let s2 = self.next_rand();
                        let s3 = self.next_rand();
                        let s4 = self.next_rand();
                        self.push_particle(PixelParticle {
                            nx: 0.94,
                            ny: 0.44 + (s1 - 0.5) * 0.10,
                            vx: 0.55 + s2 * 0.25,
                            vy: (s3 - 0.5) * 0.18,
                            life: 0.0,
                            max_life: 0.38 + s4 * 0.15,
                            kind: ParticleKind::SparkCyan,
                        });
                    }
                }
            }
            AgentPhase::WaitingQuestion | AgentPhase::WaitingApproval => {
                // Gentle golden-cyan attention glints rising around curious dragon
                if self.spawn_accum >= 0.45 {
                    self.spawn_accum = 0.0;
                    let r1 = self.next_rand();
                    let r2 = self.next_rand();
                    let kind = if r1 > 0.5 {
                        ParticleKind::SparkGold
                    } else {
                        ParticleKind::SparkCyan
                    };
                    self.push_particle(PixelParticle {
                        nx: 0.35 + r2 * 0.45,
                        ny: 0.14,
                        vx: (r1 - 0.5) * 0.18,
                        vy: -0.26 - r2 * 0.12,
                        life: 0.0,
                        max_life: 0.75,
                        kind,
                    });
                }
            }
            AgentPhase::Idle if self.is_sleepy(phase) => {
                if self.spawn_accum >= 1.35 {
                    self.spawn_accum = 0.0;
                    self.push_particle(PixelParticle {
                        nx: 0.62,
                        ny: 0.16,
                        vx: 0.14,
                        vy: -0.26,
                        life: 0.0,
                        max_life: 1.8,
                        kind: ParticleKind::SleepZ,
                    });
                }
            }
            _ => {
                self.spawn_accum = 0.0;
            }
        }
    }

    /// Selects the current articulated pixel-art frame plus smooth micro-offset `(dx, dy)` in normalized sprite units.
    pub fn sample_pose(&self, phase: AgentPhase, reduced_motion: bool) -> (usize, f32, f32) {
        if reduced_motion {
            let fr = if self.pet_timer > 0.0 || phase == AgentPhase::Done {
                FRAME_HAPPY_HOP
            } else if phase == AgentPhase::Error || self.alert_timer > 0.0 {
                FRAME_ALERT
            } else if matches!(
                phase,
                AgentPhase::WaitingQuestion | AgentPhase::WaitingApproval
            ) {
                FRAME_IDLE_CURIOUS
            } else if matches!(phase, AgentPhase::Thinking | AgentPhase::ToolRunning) {
                FRAME_FLY_UP
            } else {
                FRAME_IDLE_0
            };
            return (fr, 0.0, 0.0);
        }

        // 1. Direct interactive pet reaction takes joyful priority!
        if self.pet_timer > 0.0 {
            let p = (1.35 - self.pet_timer).max(0.0);
            let hop = -(p * PI * 2.4).sin().abs() * 0.14;
            let fr = if hop < -0.04 {
                FRAME_HAPPY_HOP
            } else if self.pet_streak >= 2 {
                FRAME_IDLE_FLUTTER
            } else {
                FRAME_IDLE_TAIL_UP
            };
            return (fr, 0.0, hop);
        }

        // 2. Error / Alert recoil
        if phase == AgentPhase::Error || self.alert_timer > 0.0 {
            let wobble = (self.elapsed * 32.0).sin() * 0.035 * (self.alert_timer / 1.6).clamp(0.15, 1.0);
            return (FRAME_ALERT, wobble, 0.0);
        }

        match phase {
            AgentPhase::Thinking => {
                // Fluid 4-stage aerodynamic forward-leaning wing flap + smooth hover sine wave
                let cycle = [
                    FRAME_FLY_UP,
                    FRAME_FLY_MID_DOWN,
                    FRAME_FLY_DOWN,
                    FRAME_FLY_MID_UP,
                ];
                let idx = ((self.elapsed * 9.5) as usize) % cycle.len();
                let bob_y = -(self.elapsed * 4.8).sin() * 0.055;
                let bob_x = (self.elapsed * 2.4).cos() * 0.025;
                (cycle[idx], bob_x, bob_y)
            }
            AgentPhase::ToolRunning => {
                // Energetic forward dive + wing strokes + periodic snout energy cast frame!
                let step = ((self.elapsed * 11.5) as usize) % 10;
                let fr = match step {
                    0 => FRAME_FLY_UP,
                    1 => FRAME_FLY_MID_DOWN,
                    2 => FRAME_FLY_DOWN,
                    3 => FRAME_FLY_MID_UP,
                    4 => FRAME_FLY_CAST,
                    5 => FRAME_FLY_MID_DOWN,
                    6 => FRAME_FLY_DOWN,
                    7 => FRAME_FLY_MID_UP,
                    8 => FRAME_FLY_UP,
                    _ => FRAME_FLY_CAST,
                };
                let bob_y = -(self.elapsed * 6.0).sin() * 0.065;
                let bob_x = 0.02 + (self.elapsed * 3.0).cos() * 0.025;
                (fr, bob_x, bob_y)
            }
            AgentPhase::Done => {
                // Joyful 2-bounce celebration leap!
                let hop = -(self.elapsed * PI * 3.0).sin().abs() * 0.16;
                let fr = if hop < -0.045 {
                    FRAME_HAPPY_HOP
                } else {
                    FRAME_IDLE_TAIL_UP
                };
                (fr, 0.0, hop)
            }
            AgentPhase::WaitingQuestion | AgentPhase::WaitingApproval => {
                // Attentive curious perk + gentle inviting hop & wing flutter to get user's attention!
                let t = self.elapsed % 2.2;
                let hop = if (0.0..0.42).contains(&t) {
                    -(t / 0.42 * PI).sin() * 0.09
                } else {
                    0.0
                };
                let fr = if (0.0..0.42).contains(&t) {
                    FRAME_IDLE_FLUTTER
                } else if (1.65..1.80).contains(&t) {
                    FRAME_IDLE_BLINK
                } else {
                    FRAME_IDLE_CURIOUS
                };
                (fr, 0.0, hop)
            }
            AgentPhase::Error => (FRAME_ALERT, 0.0, 0.0),
            AgentPhase::Idle | AgentPhase::Offline => {
                if self.is_sleepy(phase) {
                    // Slow peaceful breathing while curled up asleep
                    let fr = if ((self.elapsed * 0.65) as usize) % 2 == 0 {
                        FRAME_IDLE_SLEEPY
                    } else {
                        FRAME_IDLE_BREATHE
                    };
                    return (fr, 0.0, 0.0);
                }

                // Curious forward glance when cursor approaches!
                if self.cursor_near {
                    let sub = self.elapsed % 2.4;
                    let fr = if sub > 2.22 {
                        FRAME_IDLE_BLINK
                    } else if sub > 1.2 {
                        FRAME_IDLE_CURIOUS
                    } else {
                        FRAME_IDLE_TAIL_UP
                    };
                    return (fr, 0.0, 0.0);
                }

                // Diverse, organic 12-second living idle choreography (never robotic!)
                let t = self.elapsed % 12.0;
                let fr = if (3.10..3.26).contains(&t)
                    || (7.40..7.55).contains(&t)
                    || (7.68..7.82).contains(&t) // cute double-blink!
                {
                    FRAME_IDLE_BLINK
                } else if (8.6..9.15).contains(&t) {
                    // Spontaneous joyful wing flutter / stretch!
                    if (((t - 8.6) * 10.0) as usize) % 2 == 0 {
                        FRAME_IDLE_FLUTTER
                    } else {
                        FRAME_IDLE_TAIL_UP
                    }
                } else if (5.0..6.1).contains(&t) {
                    // Curious look-around
                    FRAME_IDLE_CURIOUS
                } else if (1.4..2.3).contains(&t) || (10.2..11.1).contains(&t) {
                    // Soft breathing exhale
                    FRAME_IDLE_BREATHE
                } else if (4.0..4.8).contains(&t) || (9.3..10.0).contains(&t) {
                    // Playful tail wag up
                    FRAME_IDLE_TAIL_UP
                } else {
                    FRAME_IDLE_0
                };
                (fr, 0.0, 0.0)
            }
        }
    }
}

/// GPU-cached 14-frame crisp pixel-art atlas (< 50 KB total VRAM).
pub struct DragonAtlas {
    frames: Vec<ID2D1Bitmap1>,
}

impl DragonAtlas {
    pub fn new(ctx: &ID2D1DeviceContext) -> Result<Self> {
        let mut frames = Vec::with_capacity(FRAME_COUNT);
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };

        let mut rgba_buf = vec![0u8; (DRAGON_W * DRAGON_H * 4) as usize];
        for frame_indices in &FRAMES {
            for (i, &pal_idx) in frame_indices.iter().enumerate() {
                let bgra = PALETTE_BGRA[pal_idx as usize];
                let off = i * 4;
                rgba_buf[off] = bgra[0];
                rgba_buf[off + 1] = bgra[1];
                rgba_buf[off + 2] = bgra[2];
                rgba_buf[off + 3] = bgra[3];
            }
            let bmp = unsafe {
                ctx.CreateBitmap(
                    windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                        width: DRAGON_W,
                        height: DRAGON_H,
                    },
                    Some(rgba_buf.as_ptr() as *const core::ffi::c_void),
                    DRAGON_W * 4,
                    &props,
                )?
            };
            frames.push(bmp);
        }

        Ok(Self { frames })
    }

    pub fn draw(
        &self,
        ctx: &ID2D1DeviceContext,
        anim: &DragonAnimator,
        phase: AgentPhase,
        reduced_motion: bool,
        dest: D2D_RECT_F,
    ) {
        let (frame_idx, dx_norm, dy_norm) = anim.sample_pose(phase, reduced_motion);
        let Some(bmp) = self.frames.get(frame_idx) else {
            return;
        };

        let w = dest.right - dest.left;
        let h = dest.bottom - dest.top;
        let shifted = D2D_RECT_F {
            left: dest.left + dx_norm * w,
            top: dest.top + dy_norm * h,
            right: dest.right + dx_norm * w,
            bottom: dest.bottom + dy_norm * h,
        };

        unsafe {
            ctx.DrawBitmap(
                bmp,
                Some(&shifted),
                1.0,
                D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                None,
                None,
            );
        }

        // Render crisp pixel particles around the dragon
        let px_unit = (w / DRAGON_W as f32).clamp(1.0, 3.0);
        for p in &anim.particles {
            let t = (p.life / p.max_life).clamp(0.0, 1.0);
            let alpha = if t < 0.2 {
                t / 0.2
            } else {
                (1.0 - (t - 0.2) / 0.8).clamp(0.0, 1.0)
            };
            let px = dest.left + p.nx * w;
            let py = dest.top + p.ny * h;

            match p.kind {
                ParticleKind::SparkCyan => {
                    fill_pixel_rect(ctx, px, py, px_unit * 1.4, px_unit * 1.4, D2D1_COLOR_F { r: 0.22, g: 0.78, b: 0.99, a: alpha });
                }
                ParticleKind::SparkPink => {
                    fill_pixel_rect(ctx, px, py, px_unit * 1.4, px_unit * 1.4, D2D1_COLOR_F { r: 0.98, g: 0.30, b: 0.62, a: alpha });
                }
                ParticleKind::SparkGold => {
                    fill_pixel_rect(ctx, px, py, px_unit * 1.4, px_unit * 1.4, D2D1_COLOR_F { r: 0.99, g: 0.78, b: 0.22, a: alpha });
                }
                ParticleKind::Heart => {
                    // Crisp 5x4 pixel magenta heart
                    let col = D2D1_COLOR_F { r: 0.99, g: 0.32, b: 0.60, a: alpha };
                    let s = (px_unit * 0.95).max(1.2);
                    const HEART: [(f32, f32); 11] = [
                        (1.0, 0.0), (3.0, 0.0),
                        (0.0, 1.0), (1.0, 1.0), (2.0, 1.0), (3.0, 1.0), (4.0, 1.0),
                        (1.0, 2.0), (2.0, 2.0), (3.0, 2.0),
                        (2.0, 3.0),
                    ];
                    for (hx, hy) in HEART {
                        fill_pixel_rect(ctx, px + hx * s, py + hy * s, s, s, col);
                    }
                }
                ParticleKind::SleepZ => {
                    // Tiny crisp 4x4 pixel 'z' glyph
                    let col = D2D1_COLOR_F { r: 0.65, g: 0.78, b: 0.98, a: alpha * 0.85 };
                    let s = (px_unit * 0.85).max(1.1);
                    const Z_PX: [(f32, f32); 8] = [
                        (0.0, 0.0), (1.0, 0.0), (2.0, 0.0),
                        (2.0, 1.0), (1.0, 2.0),
                        (0.0, 3.0), (1.0, 3.0), (2.0, 3.0),
                    ];
                    for (zx, zy) in Z_PX {
                        fill_pixel_rect(ctx, px + zx * s, py + zy * s, s, s, col);
                    }
                }
            }
        }
    }
}

fn fill_pixel_rect(ctx: &ID2D1DeviceContext, x: f32, y: f32, w: f32, h: f32, col: D2D1_COLOR_F) {
    unsafe {
        if let Ok(b) = ctx.CreateSolidColorBrush(&col, None) {
            ctx.FillRectangle(
                &D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                },
                &b,
            );
        }
    }
}
