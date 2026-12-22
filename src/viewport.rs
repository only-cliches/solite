//! Host viewport/environment state.
//!
//! `winit` gives solite a useful cross-platform baseline: size, scale, and
//! common input events. Mobile hosts need a richer contract, because safe
//! areas, virtual keyboards, orientation, color scheme, and text scale affect
//! layout even when the drawable surface size is unchanged.

use blitz_traits::shell::ColorScheme as BlitzColorScheme;

/// Insets in logical/CSS pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Insets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Insets {
    pub const ZERO: Self = Self {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    };

    pub fn new(top: f32, right: f32, bottom: f32, left: f32) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
        .normalized()
    }

    pub(crate) fn normalized(self) -> Self {
        let clamp = |value: f32| {
            if value.is_finite() {
                value.max(0.0)
            } else {
                0.0
            }
        };
        Self {
            top: clamp(self.top),
            right: clamp(self.right),
            bottom: clamp(self.bottom),
            left: clamp(self.left),
        }
    }
}

/// Logical viewport orientation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewportOrientation {
    Portrait,
    Landscape,
}

impl ViewportOrientation {
    pub fn from_size(width: u32, height: u32) -> Self {
        if width > height {
            Self::Landscape
        } else {
            Self::Portrait
        }
    }

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Portrait => "portrait",
            Self::Landscape => "landscape",
        }
    }
}

/// Host/system color-scheme preference.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ViewportColorScheme {
    #[default]
    Light,
    Dark,
}

impl ViewportColorScheme {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub(crate) const fn to_blitz(self) -> BlitzColorScheme {
        match self {
            Self::Light => BlitzColorScheme::Light,
            Self::Dark => BlitzColorScheme::Dark,
        }
    }
}

/// The full viewport state a host knows about.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportEnvironment {
    /// Width in logical/CSS pixels.
    pub logical_width: u32,
    /// Height in logical/CSS pixels.
    pub logical_height: u32,
    /// Device pixel ratio. Physical texture size is logical size multiplied by
    /// this value.
    pub scale_factor: f64,
    /// Safe-area insets in logical/CSS pixels.
    pub safe_area: Insets,
    /// Virtual keyboard occlusion from the bottom edge, in logical/CSS pixels.
    pub keyboard_inset: f32,
    /// Current logical orientation.
    pub orientation: ViewportOrientation,
    /// Host/system color-scheme preference.
    pub color_scheme: ViewportColorScheme,
    /// User/system text scaling. `1.0` means no additional scaling.
    pub text_scale_factor: f32,
}

impl ViewportEnvironment {
    pub fn new(logical_width: u32, logical_height: u32, scale_factor: f64) -> Self {
        Self {
            logical_width,
            logical_height,
            scale_factor,
            safe_area: Insets::ZERO,
            keyboard_inset: 0.0,
            orientation: ViewportOrientation::from_size(logical_width, logical_height),
            color_scheme: ViewportColorScheme::Light,
            text_scale_factor: 1.0,
        }
        .normalized()
    }

    /// Build an environment from a drawable surface size in physical pixels.
    ///
    /// Fullscreen hosts usually receive physical dimensions from their swapchain
    /// or native surface. Solite lays out in logical/CSS pixels, so the
    /// dimensions are divided by `scale_factor` and rounded.
    pub fn from_physical_size(
        physical_width: u32,
        physical_height: u32,
        scale_factor: f64,
    ) -> Self {
        let scale_factor = normalize_scale_factor(scale_factor);
        let (logical_width, logical_height) =
            physical_to_logical_size(physical_width, physical_height, scale_factor);
        Self::new(logical_width, logical_height, scale_factor)
    }

    pub fn with_logical_size(mut self, logical_width: u32, logical_height: u32) -> Self {
        self.logical_width = logical_width;
        self.logical_height = logical_height;
        self.orientation = ViewportOrientation::from_size(logical_width, logical_height);
        self.normalized()
    }

    pub fn with_scale_factor(mut self, scale_factor: f64) -> Self {
        self.scale_factor = scale_factor;
        self.normalized()
    }

    pub fn with_safe_area(mut self, safe_area: Insets) -> Self {
        self.safe_area = safe_area;
        self.normalized()
    }

    pub fn with_keyboard_inset(mut self, keyboard_inset: f32) -> Self {
        self.keyboard_inset = keyboard_inset;
        self.normalized()
    }

    pub fn with_orientation(mut self, orientation: ViewportOrientation) -> Self {
        self.orientation = orientation;
        self.normalized()
    }

    pub fn with_color_scheme(mut self, color_scheme: ViewportColorScheme) -> Self {
        self.color_scheme = color_scheme;
        self.normalized()
    }

    pub fn with_text_scale_factor(mut self, text_scale_factor: f32) -> Self {
        self.text_scale_factor = text_scale_factor;
        self.normalized()
    }

    pub(crate) fn normalized(self) -> Self {
        let scale_factor = if self.scale_factor.is_finite() && self.scale_factor > 0.0 {
            self.scale_factor
        } else {
            1.0
        };
        let keyboard_inset = if self.keyboard_inset.is_finite() {
            self.keyboard_inset.max(0.0)
        } else {
            0.0
        };
        let text_scale_factor =
            if self.text_scale_factor.is_finite() && self.text_scale_factor > 0.0 {
                self.text_scale_factor
            } else {
                1.0
            };
        Self {
            logical_width: self.logical_width.max(1),
            logical_height: self.logical_height.max(1),
            scale_factor,
            safe_area: self.safe_area.normalized(),
            keyboard_inset,
            orientation: self.orientation,
            color_scheme: self.color_scheme,
            text_scale_factor,
        }
    }

    pub fn physical_size(self) -> (u32, u32) {
        let env = self.normalized();
        (
            ((env.logical_width as f64) * env.scale_factor)
                .round()
                .max(1.0) as u32,
            ((env.logical_height as f64) * env.scale_factor)
                .round()
                .max(1.0) as u32,
        )
    }

    pub(crate) fn css_variables(self) -> [(&'static str, String); 11] {
        let env = self.normalized();
        [
            (
                "--solite-viewport-width",
                format!("{}px", env.logical_width),
            ),
            (
                "--solite-viewport-height",
                format!("{}px", env.logical_height),
            ),
            ("--solite-scale-factor", format_number(env.scale_factor)),
            ("--solite-safe-area-inset-top", format_px(env.safe_area.top)),
            (
                "--solite-safe-area-inset-right",
                format_px(env.safe_area.right),
            ),
            (
                "--solite-safe-area-inset-bottom",
                format_px(env.safe_area.bottom),
            ),
            (
                "--solite-safe-area-inset-left",
                format_px(env.safe_area.left),
            ),
            (
                "--solite-keyboard-inset-bottom",
                format_px(env.keyboard_inset),
            ),
            (
                "--solite-bottom-occlusion",
                format_px(env.safe_area.bottom.max(env.keyboard_inset)),
            ),
            (
                "--solite-text-scale-factor",
                format_number(env.text_scale_factor as f64),
            ),
            (
                "--solite-usable-height",
                format_px(
                    (env.logical_height as f32
                        - env.safe_area.top
                        - env.safe_area.bottom.max(env.keyboard_inset))
                    .max(0.),
                ),
            ),
        ]
    }

    pub(crate) fn data_attributes(self) -> [(&'static str, &'static str); 3] {
        let env = self.normalized();
        [
            ("data-solite-orientation", env.orientation.as_str()),
            ("data-solite-color-scheme", env.color_scheme.as_str()),
            (
                "data-solite-keyboard-visible",
                if env.keyboard_inset > 0.0 {
                    "true"
                } else {
                    "false"
                },
            ),
        ]
    }
}

impl Default for ViewportEnvironment {
    fn default() -> Self {
        Self::new(1, 1, 1.0)
    }
}

/// Stateful viewport adapter for native fullscreen hosts.
///
/// Platform callbacks tend to arrive as separate signals: drawable size,
/// device scale, safe-area insets, keyboard occlusion, theme, and text scale.
/// `FullscreenViewport` collects those values into a single normalized
/// [`ViewportEnvironment`] and tracks whether the environment still needs to
/// be applied to an [`Instance`](crate::Instance).
#[derive(Debug, Clone)]
pub struct FullscreenViewport {
    environment: ViewportEnvironment,
    applied: Option<ViewportEnvironment>,
}

impl FullscreenViewport {
    /// Create a fullscreen viewport from logical/CSS dimensions.
    pub fn new(logical_width: u32, logical_height: u32, scale_factor: f64) -> Self {
        Self::from_environment(ViewportEnvironment::new(
            logical_width,
            logical_height,
            scale_factor,
        ))
    }

    /// Create a fullscreen viewport from physical drawable dimensions.
    pub fn from_physical_size(
        physical_width: u32,
        physical_height: u32,
        scale_factor: f64,
    ) -> Self {
        Self::from_environment(ViewportEnvironment::from_physical_size(
            physical_width,
            physical_height,
            scale_factor,
        ))
    }

    /// Create a controller around an existing environment.
    pub fn from_environment(environment: ViewportEnvironment) -> Self {
        Self {
            environment: environment.normalized(),
            applied: None,
        }
    }

    /// Current normalized environment.
    pub fn environment(&self) -> ViewportEnvironment {
        self.environment
    }

    /// Whether the current environment differs from the last value returned by
    /// [`take_changed_environment`](Self::take_changed_environment).
    pub fn is_dirty(&self) -> bool {
        self.applied != Some(self.environment)
    }

    /// Mark the current environment as already applied.
    pub fn mark_applied(&mut self) {
        self.applied = Some(self.environment);
    }

    /// Return the current environment only when it changed since last apply.
    pub fn take_changed_environment(&mut self) -> Option<ViewportEnvironment> {
        if self.is_dirty() {
            self.mark_applied();
            Some(self.environment)
        } else {
            None
        }
    }

    /// Replace the complete environment.
    pub fn set_environment(&mut self, environment: ViewportEnvironment) -> bool {
        self.replace_environment(environment)
    }

    /// Update logical/CSS viewport dimensions.
    pub fn set_logical_size(&mut self, logical_width: u32, logical_height: u32) -> bool {
        self.replace_environment(
            self.environment
                .with_logical_size(logical_width, logical_height),
        )
    }

    /// Update physical drawable dimensions using the current scale factor.
    pub fn set_physical_size(&mut self, physical_width: u32, physical_height: u32) -> bool {
        let (logical_width, logical_height) = physical_to_logical_size(
            physical_width,
            physical_height,
            self.environment.scale_factor,
        );
        self.set_logical_size(logical_width, logical_height)
    }

    /// Update physical drawable dimensions and device scale together.
    pub fn set_physical_surface(
        &mut self,
        physical_width: u32,
        physical_height: u32,
        scale_factor: f64,
    ) -> bool {
        let scale_factor = if is_valid_scale_factor(scale_factor) {
            scale_factor
        } else {
            self.environment.scale_factor
        };
        let (logical_width, logical_height) =
            physical_to_logical_size(physical_width, physical_height, scale_factor);
        self.replace_environment(
            self.environment
                .with_scale_factor(scale_factor)
                .with_logical_size(logical_width, logical_height),
        )
    }

    /// Update the device scale while preserving logical dimensions.
    pub fn set_scale_factor(&mut self, scale_factor: f64) -> bool {
        if !is_valid_scale_factor(scale_factor) {
            return false;
        }
        self.replace_environment(self.environment.with_scale_factor(scale_factor))
    }

    /// Update safe-area insets in logical/CSS pixels.
    pub fn set_safe_area(&mut self, safe_area: Insets) -> bool {
        self.replace_environment(self.environment.with_safe_area(safe_area))
    }

    /// Update safe-area insets supplied in physical pixels.
    pub fn set_safe_area_physical(&mut self, safe_area: Insets) -> bool {
        self.set_safe_area(self.physical_insets_to_logical(safe_area))
    }

    /// Update bottom virtual-keyboard occlusion in logical/CSS pixels.
    pub fn set_keyboard_inset(&mut self, keyboard_inset: f32) -> bool {
        self.replace_environment(self.environment.with_keyboard_inset(keyboard_inset))
    }

    /// Update bottom virtual-keyboard occlusion supplied in physical pixels.
    pub fn set_keyboard_inset_physical(&mut self, keyboard_inset: f32) -> bool {
        self.set_keyboard_inset(self.physical_length_to_logical(keyboard_inset))
    }

    /// Clear any virtual-keyboard occlusion.
    pub fn clear_keyboard_inset(&mut self) -> bool {
        self.set_keyboard_inset(0.0)
    }

    /// Update system color-scheme preference.
    pub fn set_color_scheme(&mut self, color_scheme: ViewportColorScheme) -> bool {
        self.replace_environment(self.environment.with_color_scheme(color_scheme))
    }

    /// Update system/user text scaling.
    pub fn set_text_scale_factor(&mut self, text_scale_factor: f32) -> bool {
        self.replace_environment(self.environment.with_text_scale_factor(text_scale_factor))
    }

    /// Override orientation when the platform reports it explicitly.
    pub fn set_orientation(&mut self, orientation: ViewportOrientation) -> bool {
        self.replace_environment(self.environment.with_orientation(orientation))
    }

    fn replace_environment(&mut self, environment: ViewportEnvironment) -> bool {
        let environment = environment.normalized();
        if self.environment == environment {
            return false;
        }
        self.environment = environment;
        true
    }

    fn physical_insets_to_logical(&self, insets: Insets) -> Insets {
        Insets::new(
            self.physical_length_to_logical(insets.top),
            self.physical_length_to_logical(insets.right),
            self.physical_length_to_logical(insets.bottom),
            self.physical_length_to_logical(insets.left),
        )
    }

    fn physical_length_to_logical(&self, value: f32) -> f32 {
        if value.is_finite() {
            (value / self.environment.scale_factor as f32).max(0.0)
        } else {
            0.0
        }
    }
}

fn format_px(value: f32) -> String {
    format!("{}px", format_number(value.max(0.0) as f64))
}

fn format_number(value: f64) -> String {
    let mut s = format!("{value:.3}");
    while s.contains('.') && s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    s
}

fn is_valid_scale_factor(scale_factor: f64) -> bool {
    scale_factor.is_finite() && scale_factor > 0.0
}

fn normalize_scale_factor(scale_factor: f64) -> f64 {
    if is_valid_scale_factor(scale_factor) {
        scale_factor
    } else {
        1.0
    }
}

fn physical_to_logical_size(
    physical_width: u32,
    physical_height: u32,
    scale_factor: f64,
) -> (u32, u32) {
    let scale_factor = normalize_scale_factor(scale_factor);
    (
        ((physical_width as f64) / scale_factor).round().max(1.0) as u32,
        ((physical_height as f64) / scale_factor).round().max(1.0) as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_invalid_values() {
        let env = ViewportEnvironment {
            logical_width: 0,
            logical_height: 0,
            scale_factor: f64::NAN,
            safe_area: Insets::new(-1.0, f32::NAN, 3.0, 4.0),
            keyboard_inset: f32::NAN,
            orientation: ViewportOrientation::Landscape,
            color_scheme: ViewportColorScheme::Dark,
            text_scale_factor: 0.0,
        }
        .normalized();

        assert_eq!(env.logical_width, 1);
        assert_eq!(env.logical_height, 1);
        assert_eq!(env.scale_factor, 1.0);
        assert_eq!(env.safe_area, Insets::new(0.0, 0.0, 3.0, 4.0));
        assert_eq!(env.keyboard_inset, 0.0);
        assert_eq!(env.text_scale_factor, 1.0);
    }

    #[test]
    fn exposes_mobile_css_values() {
        let env = ViewportEnvironment::new(390, 844, 3.0)
            .with_safe_area(Insets::new(47.0, 0.0, 34.0, 0.0))
            .with_keyboard_inset(301.0)
            .with_color_scheme(ViewportColorScheme::Dark);

        let vars = env.css_variables();
        assert!(vars.contains(&("--solite-viewport-width", "390px".to_string())));
        assert!(vars.contains(&("--solite-keyboard-inset-bottom", "301px".to_string())));
        assert!(vars.contains(&("--solite-usable-height", "496px".to_string())));

        let attrs = env.data_attributes();
        assert!(attrs.contains(&("data-solite-orientation", "portrait")));
        assert!(attrs.contains(&("data-solite-color-scheme", "dark")));
        assert!(attrs.contains(&("data-solite-keyboard-visible", "true")));
    }

    #[test]
    fn creates_environment_from_physical_size() {
        let env = ViewportEnvironment::from_physical_size(1170, 2532, 3.0);

        assert_eq!(env.logical_width, 390);
        assert_eq!(env.logical_height, 844);
        assert_eq!(env.scale_factor, 3.0);
        assert_eq!(env.physical_size(), (1170, 2532));
    }

    #[test]
    fn fullscreen_viewport_converts_platform_values_and_tracks_changes() {
        let mut viewport = FullscreenViewport::from_physical_size(1170, 2532, 3.0);
        assert!(viewport.is_dirty());

        viewport.set_safe_area_physical(Insets::new(141.0, 0.0, 102.0, 0.0));
        viewport.set_keyboard_inset_physical(903.0);
        viewport.set_color_scheme(ViewportColorScheme::Dark);
        viewport.set_text_scale_factor(1.2);

        let env = viewport
            .take_changed_environment()
            .expect("initial environment should be dirty");
        assert_eq!(env.logical_width, 390);
        assert_eq!(env.logical_height, 844);
        assert_eq!(env.safe_area, Insets::new(47.0, 0.0, 34.0, 0.0));
        assert_eq!(env.keyboard_inset, 301.0);
        assert_eq!(env.color_scheme, ViewportColorScheme::Dark);
        assert_eq!(env.text_scale_factor, 1.2);
        assert_eq!(viewport.take_changed_environment(), None);

        assert!(viewport.set_keyboard_inset(0.0));
        let env = viewport
            .take_changed_environment()
            .expect("keyboard clear should be dirty");
        assert_eq!(env.keyboard_inset, 0.0);
    }

    #[test]
    fn fullscreen_surface_updates_preserve_platform_state() {
        let mut viewport = FullscreenViewport::from_physical_size(1170, 2532, 3.0);
        viewport.set_safe_area(Insets::new(47.0, 0.0, 34.0, 0.0));
        viewport.set_keyboard_inset(301.0);
        viewport.set_color_scheme(ViewportColorScheme::Dark);
        viewport.mark_applied();

        assert!(viewport.set_physical_surface(2532, 1170, 3.0));

        let env = viewport.environment();
        assert_eq!(env.logical_width, 844);
        assert_eq!(env.logical_height, 390);
        assert_eq!(env.orientation, ViewportOrientation::Landscape);
        assert_eq!(env.safe_area, Insets::new(47.0, 0.0, 34.0, 0.0));
        assert_eq!(env.keyboard_inset, 301.0);
        assert_eq!(env.color_scheme, ViewportColorScheme::Dark);
        assert!(viewport.is_dirty());
    }
}
