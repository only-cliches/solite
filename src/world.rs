//! Engine-independent world-space surface geometry and input routing.
//!
//! Hosts adapt their instance or Bevy core to [`WorldInputHost`]. A single
//! instance key may be mounted on several surfaces; routing and capture still
//! remember which surface received each pointer's down event.

use std::collections::HashMap;

use crate::{InputError, InputResult, Instance, PointerEvent, PointerId, PointerPhase};

pub type WorldSurfaceId = u64;
pub type WorldInstanceId = u64;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    fn dot(self, rhs: Self) -> f32 {
        self.x * rhs.x + self.y * rhs.y + self.z * rhs.z
    }
    fn cross(self, rhs: Self) -> Self {
        Self::new(
            self.y * rhs.z - self.z * rhs.y,
            self.z * rhs.x - self.x * rhs.z,
            self.x * rhs.y - self.y * rhs.x,
        )
    }
    fn length_squared(self) -> f32 {
        self.dot(self)
    }
    fn normalized(self) -> Option<Self> {
        let len = self.length_squared().sqrt();
        (len > 1e-7).then(|| self / len)
    }
}

impl std::ops::Add for Vec3 {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }
}
impl std::ops::Sub for Vec3 {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }
}
impl std::ops::Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, rhs: f32) -> Self {
        Self::new(self.x * rhs, self.y * rhs, self.z * rhs)
    }
}
impl std::ops::Div<f32> for Vec3 {
    type Output = Self;
    fn div(self, rhs: f32) -> Self {
        self * (1.0 / rhs)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
}

impl Ray {
    pub fn new(origin: Vec3, direction: Vec3) -> Option<Self> {
        Some(Self {
            origin,
            direction: direction.normalized()?,
        })
    }
    fn at(self, t: f32) -> Vec3 {
        self.origin + self.direction * t
    }

    /// Intersect a plane defined by a point and normal. Returns the forward
    /// ray distance and world point; parallel and behind-origin hits are None.
    pub fn intersect_plane(self, point: Vec3, normal: Vec3) -> Option<(f32, Vec3)> {
        let normal = normal.normalized()?;
        let denominator = self.direction.dot(normal);
        if denominator.abs() < 1e-7 {
            return None;
        }
        let distance = (point - self.origin).dot(normal) / denominator;
        (distance >= 0.0).then(|| (distance, self.at(distance)))
    }
}

/// A planar quad with corners ordered top-left, top-right, bottom-right,
/// bottom-left. Width and height in world space are carried by these points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad {
    pub corners: [Vec3; 4],
}

impl Quad {
    pub const fn new(corners: [Vec3; 4]) -> Self {
        Self { corners }
    }

    /// A centered, axis-aligned quad in the XY plane.
    pub fn xy(center: Vec3, width: f32, height: f32) -> Self {
        let hw = width / 2.0;
        let hh = height / 2.0;
        Self::new([
            Vec3::new(center.x - hw, center.y + hh, center.z),
            Vec3::new(center.x + hw, center.y + hh, center.z),
            Vec3::new(center.x + hw, center.y - hh, center.z),
            Vec3::new(center.x - hw, center.y - hh, center.z),
        ])
    }

    /// Ray-plane intersection including extrapolated coordinates outside the
    /// quad. Returned local coordinates are normalized and may be out of range.
    pub fn project(&self, ray: Ray) -> Option<QuadPoint> {
        let [a, b, _, d] = self.corners;
        let u = b - a;
        let v = d - a;
        let normal = u.cross(v).normalized()?;
        let (distance, point) = ray.intersect_plane(a, normal)?;
        let rel = point - a;
        let uu = u.dot(u);
        let uv = u.dot(v);
        let vv = v.dot(v);
        let ru = rel.dot(u);
        let rv = rel.dot(v);
        let det = uu * vv - uv * uv;
        if det.abs() < 1e-9 {
            return None;
        }
        let local_u = (ru * vv - rv * uv) / det;
        let local_v = (rv * uu - ru * uv) / det;
        Some(QuadPoint {
            distance,
            point,
            u: local_u,
            v: local_v,
        })
    }

    /// Return the nearest positive ray intersection that lies inside the quad.
    /// The two triangles also handle planar non-parallelogram quads accurately.
    pub fn intersect(&self, ray: Ray) -> Option<QuadPoint> {
        let mut best: Option<QuadPoint> = None;
        for (indices, uv) in [
            ([0, 1, 2], [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)]),
            ([0, 2, 3], [(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        ] {
            let [a, b, c] = indices.map(|i| self.corners[i]);
            let e1 = b - a;
            let e2 = c - a;
            let p = ray.direction.cross(e2);
            let det = e1.dot(p);
            if det.abs() < 1e-8 {
                continue;
            }
            let inv = 1.0 / det;
            let tvec = ray.origin - a;
            let beta = tvec.dot(p) * inv;
            let q = tvec.cross(e1);
            let gamma = ray.direction.dot(q) * inv;
            let distance = e2.dot(q) * inv;
            let alpha = 1.0 - beta - gamma;
            const EPS: f32 = 1e-6;
            if distance < 0.0 || alpha < -EPS || beta < -EPS || gamma < -EPS {
                continue;
            }
            let u = alpha * uv[0].0 + beta * uv[1].0 + gamma * uv[2].0;
            let v = alpha * uv[0].1 + beta * uv[1].1 + gamma * uv[2].1;
            let hit = QuadPoint {
                distance,
                point: ray.at(distance),
                u,
                v,
            };
            if best.is_none_or(|b| hit.distance < b.distance) {
                best = Some(hit);
            }
        }
        best
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuadPoint {
    pub distance: f32,
    pub point: Vec3,
    /// Normalized surface coordinates; project() can return values outside 0..1.
    pub u: f32,
    pub v: f32,
}

/// Affine mapping from normalized surface coordinates to texture UVs. This
/// handles atlas placement, vertical flipping and rotated texture regions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UvTransform {
    pub origin: [f32; 2],
    pub u_axis: [f32; 2],
    pub v_axis: [f32; 2],
}

impl UvTransform {
    pub const IDENTITY: Self = Self {
        origin: [0.0, 0.0],
        u_axis: [1.0, 0.0],
        v_axis: [0.0, 1.0],
    };
    pub const fn new(origin: [f32; 2], u_axis: [f32; 2], v_axis: [f32; 2]) -> Self {
        Self {
            origin,
            u_axis,
            v_axis,
        }
    }
    pub const fn vertical_flip() -> Self {
        Self::new([0.0, 1.0], [1.0, 0.0], [0.0, -1.0])
    }
    pub fn map(self, u: f32, v: f32) -> [f32; 2] {
        [
            self.origin[0] + self.u_axis[0] * u + self.v_axis[0] * v,
            self.origin[1] + self.u_axis[1] * u + self.v_axis[1] * v,
        ]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorldSurface {
    pub id: WorldSurfaceId,
    /// Host registry key. Multiple surfaces can intentionally share it.
    pub instance: WorldInstanceId,
    pub quad: Quad,
    /// Backing texture dimensions in physical pixels.
    pub physical_width: f32,
    pub physical_height: f32,
    /// Physical pixels per logical UI pixel on each axis.
    pub scale: [f32; 2],
    pub uv_transform: UvTransform,
    pub enabled: bool,
}

impl WorldSurface {
    pub fn new(
        id: WorldSurfaceId,
        instance: WorldInstanceId,
        quad: Quad,
        width: f32,
        height: f32,
    ) -> Self {
        Self {
            id,
            instance,
            quad,
            physical_width: width,
            physical_height: height,
            scale: [1.0, 1.0],
            uv_transform: UvTransform::IDENTITY,
            enabled: true,
        }
    }
    pub fn map_uv(&self, u: f32, v: f32) -> [f32; 2] {
        self.uv_transform.map(u, v)
    }
    pub fn uv_to_logical(&self, uv: [f32; 2]) -> [f32; 2] {
        let mapped = self.uv_transform.map(uv[0], uv[1]);
        [
            mapped[0] * self.physical_width / self.scale[0].max(1e-6),
            mapped[1] * self.physical_height / self.scale[1].max(1e-6),
        ]
    }
    /// Set backing texture dimensions and the physical-to-logical pixel ratio.
    pub fn set_resolution(&mut self, physical: [u32; 2], scale: [f32; 2]) {
        self.physical_width = physical[0].max(1) as f32;
        self.physical_height = physical[1].max(1) as f32;
        self.scale = scale.map(|v| if v.is_finite() && v > 0. { v } else { 1. });
    }
    /// Dispatch an already mapped event to a single host-managed instance.
    /// For several meshes or retained routing use WorldRouter instead.
    pub fn dispatch_pointer(
        &self,
        instance: &mut Instance,
        event: PointerEvent,
    ) -> Result<InputResult, InputError> {
        if !self.enabled && event.phase != PointerPhase::Cancel {
            return Ok(InputResult::default());
        }
        instance.dispatch_pointer(event)
    }
    fn hit(&self, ray: Ray) -> Option<QuadPoint> {
        self.enabled.then(|| self.quad.intersect(ray)).flatten()
    }
    fn project(&self, ray: Ray) -> Option<QuadPoint> {
        self.enabled.then(|| self.quad.project(ray)).flatten()
    }
    fn event_at_uv(&self, mut event: PointerEvent, uv: [f32; 2]) -> PointerEvent {
        [event.x, event.y] = self.uv_to_logical(uv);
        event
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldUvHit {
    pub surface: WorldSurfaceId,
    pub uv: [f32; 2],
}

/// Host adapter for a regular Instance or a Bevy InstanceCore registry.
pub trait WorldInputHost {
    fn dispatch_pointer(
        &mut self,
        instance: WorldInstanceId,
        event: PointerEvent,
    ) -> Result<InputResult, InputError>;
    fn has_pointer_capture(&mut self, instance: WorldInstanceId, pointer: PointerId) -> bool;
}

impl WorldInputHost for HashMap<WorldInstanceId, Instance> {
    fn dispatch_pointer(
        &mut self,
        instance: WorldInstanceId,
        event: PointerEvent,
    ) -> Result<InputResult, InputError> {
        self.get_mut(&instance)
            .ok_or(InputError::Stopped)?
            .dispatch_pointer(event)
    }
    fn has_pointer_capture(&mut self, instance: WorldInstanceId, pointer: PointerId) -> bool {
        self.get(&instance)
            .is_some_and(|i| i.has_pointer_capture(pointer))
    }
}

#[derive(Clone, Copy, Debug)]
struct ActivePointer {
    surface: WorldSurfaceId,
    last_x: f32,
    last_y: f32,
    kind: crate::PointerKind,
    button: Option<crate::MouseButton>,
}

/// Routes world rays into independent UI instances and preserves per-pointer
/// surface capture. Surfaces are checked in world distance order so nearer
/// quads occlude farther quads.
#[derive(Default)]
pub struct WorldRouter {
    surfaces: Vec<WorldSurface>,
    targets: HashMap<PointerId, ActivePointer>,
    captures: HashMap<PointerId, WorldSurfaceId>,
    hovered: HashMap<PointerId, Vec<(WorldSurfaceId, WorldInstanceId, PointerEvent)>>,
}

impl WorldRouter {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn surfaces(&self) -> &[WorldSurface] {
        &self.surfaces
    }
    pub fn add_surface(&mut self, surface: WorldSurface) {
        if let Some(existing) = self.surfaces.iter_mut().find(|s| s.id == surface.id) {
            if existing.instance != surface.instance {
                self.targets
                    .retain(|_, active| active.surface != surface.id);
                self.captures.retain(|_, captured| *captured != surface.id);
            }
            *existing = surface;
            if !existing.enabled {
                self.targets.retain(|_, p| p.surface != existing.id);
                self.captures.retain(|_, id| *id != existing.id);
            }
        } else {
            self.surfaces.push(surface);
        }
    }
    pub fn surface(&self, id: WorldSurfaceId) -> Option<&WorldSurface> {
        self.surfaces.iter().find(|s| s.id == id)
    }

    pub fn dispatch_ray(
        &mut self,
        host: &mut impl WorldInputHost,
        ray: Ray,
        event: PointerEvent,
    ) -> Result<InputResult, InputError> {
        if let Some(id) = self
            .captures
            .get(&event.id)
            .copied()
            .or_else(|| self.targets.get(&event.id).map(|p| p.surface))
        {
            let Some(surface) = self.surface(id).filter(|s| s.enabled) else {
                self.targets.remove(&event.id);
                self.captures.remove(&event.id);
                return Ok(InputResult::default());
            };
            let Some(hit) = surface.hit(ray).or_else(|| surface.project(ray)) else {
                return self.dispatch_hits(host, &[], event);
            };
            return self.dispatch_candidates(host, event, [(id, [hit.u, hit.v])]);
        }
        let hits = self
            .surfaces
            .iter()
            .filter_map(|s| {
                s.hit(ray).map(|p| {
                    (
                        p.distance,
                        WorldUvHit {
                            surface: s.id,
                            uv: [p.u, p.v],
                        },
                    )
                })
            })
            .collect::<Vec<_>>();
        let mut hits = hits;
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.dispatch_hits(
            host,
            &hits.into_iter().map(|(_, h)| h).collect::<Vec<_>>(),
            event,
        )
    }

    /// Route already ordered mesh UV hits. The host controls occlusion order;
    /// hits continue until a target consumes the event. Duplicate surfaces are ignored.
    pub fn dispatch_hits(
        &mut self,
        host: &mut impl WorldInputHost,
        hits: &[WorldUvHit],
        event: PointerEvent,
    ) -> Result<InputResult, InputError> {
        if (event.phase == PointerPhase::Up || event.phase == PointerPhase::Cancel)
            && !self.targets.contains_key(&event.id)
            && !self.captures.contains_key(&event.id)
        {
            return Ok(InputResult::default());
        }
        if let Some(id) = self
            .captures
            .get(&event.id)
            .copied()
            .or_else(|| self.targets.get(&event.id).map(|p| p.surface))
        {
            let Some(hit) = hits.iter().find(|hit| hit.surface == id) else {
                let Some(active) = self.targets.get(&event.id) else {
                    return Ok(InputResult::default());
                };
                let Some(surface) = self.surface(id) else {
                    return Ok(InputResult::default());
                };
                // Missing mesh UVs cannot be extrapolated. Keep captured moves
                // at the last *logical* point, without applying the UV map twice.
                // Release outside the control so a miss cannot synthesize a click.
                let captured = self.captures.contains_key(&event.id);
                let point = if captured && event.phase != PointerPhase::Up {
                    [active.last_x, active.last_y]
                } else {
                    [-1., -1.]
                };
                let mut result = host.dispatch_pointer(surface.instance, event.at(point))?;
                result.consumed |= captured;
                if matches!(event.phase, PointerPhase::Up | PointerPhase::Cancel) {
                    self.targets.remove(&event.id);
                    self.captures.remove(&event.id);
                } else if !host.has_pointer_capture(surface.instance, event.id) {
                    self.captures.remove(&event.id);
                }
                return Ok(result);
            };
            return self.dispatch_candidates(host, event, [(id, hit.uv)]);
        }
        self.dispatch_candidates(host, event, hits.iter().map(|h| (h.surface, h.uv)))
    }

    fn dispatch_candidates(
        &mut self,
        host: &mut impl WorldInputHost,
        event: PointerEvent,
        candidates: impl IntoIterator<Item = (WorldSurfaceId, [f32; 2])>,
    ) -> Result<InputResult, InputError> {
        let mut result = InputResult::default();
        let mut seen = std::collections::HashSet::new();
        let mut first_target = None;
        let mut hovering = Vec::new();
        let mut pending_down: Option<(WorldInstanceId, PointerEvent)> = None;
        for (surface_id, uv) in candidates {
            if !uv.iter().all(|v| v.is_finite()) || !seen.insert(surface_id) {
                continue;
            }
            let Some(surface) = self.surface(surface_id).filter(|s| s.enabled) else {
                continue;
            };
            let instance = surface.instance;
            let routed = surface.event_at_uv(event, uv);
            // Passing through a decorative mesh must not leave a second
            // instance pressed or eligible for a later release.
            if let Some((previous, mut cancel)) = pending_down.take() {
                cancel.phase = PointerPhase::Cancel;
                cancel.buttons = crate::PointerButtons::default();
                let cleanup = host.dispatch_pointer(previous, cancel)?;
                result.needs_paint |= cleanup.needs_paint;
                result.jobs_pending |= cleanup.jobs_pending;
            }
            let current = host.dispatch_pointer(instance, routed)?;
            if matches!(event.phase, PointerPhase::Move | PointerPhase::Up)
                && event.kind != crate::PointerKind::Touch
            {
                hovering.push((surface_id, instance, routed));
            }
            if event.phase == PointerPhase::Down {
                pending_down = Some((instance, routed));
                first_target = Some((surface_id, routed.x, routed.y));
            }
            result = result.merge(current);
            first_target.get_or_insert((surface_id, routed.x, routed.y));
            let captured = host.has_pointer_capture(instance, event.id);
            if captured
                && (event.phase == PointerPhase::Down || self.targets.contains_key(&event.id))
            {
                self.captures.insert(event.id, surface_id);
                result.consumed = true;
            } else {
                self.captures.remove(&event.id);
            }
            if current.consumed || captured {
                first_target = Some((surface_id, routed.x, routed.y));
                break;
            }
        }
        // A missed ray still needs to end hover in the previous UI. Never
        // cancel a press or a mirrored instance reached through another mesh.
        if let Some(previous) = self.hovered.remove(&event.id) {
            for (_, instance, mut exit) in previous {
                if hovering.iter().any(|(_, id, _)| *id == instance)
                    || (event.phase == PointerPhase::Down
                        && first_target.is_some_and(|(id, _, _)| {
                            self.surface(id).is_some_and(|s| s.instance == instance)
                        }))
                    || self.targets.contains_key(&event.id)
                {
                    continue;
                }
                exit.phase = PointerPhase::Cancel;
                exit.buttons = crate::PointerButtons::default();
                let cleanup = host.dispatch_pointer(instance, exit)?;
                result.needs_paint |= cleanup.needs_paint;
                result.jobs_pending |= cleanup.jobs_pending;
            }
        }
        if !hovering.is_empty() {
            self.hovered.insert(event.id, hovering);
        }
        if event.phase == PointerPhase::Down {
            if let Some((surface, last_x, last_y)) = first_target {
                self.targets.insert(
                    event.id,
                    ActivePointer {
                        surface,
                        last_x,
                        last_y,
                        kind: event.kind,
                        button: event.button,
                    },
                );
            }
        } else if let Some(active) = self.targets.get_mut(&event.id) {
            if let Some((_, x, y)) = first_target {
                active.last_x = x;
                active.last_y = y;
            }
            active.kind = event.kind;
            active.button = event.button;
        }
        if event.phase == PointerPhase::Up || event.phase == PointerPhase::Cancel {
            self.targets.remove(&event.id);
            self.captures.remove(&event.id);
        }
        Ok(result)
    }

    pub fn set_surface_enabled(
        &mut self,
        host: &mut impl WorldInputHost,
        id: WorldSurfaceId,
        enabled: bool,
    ) -> Result<InputResult, InputError> {
        if enabled {
            if let Some(s) = self.surfaces.iter_mut().find(|s| s.id == id) {
                s.enabled = true;
            }
            return Ok(InputResult::default());
        }
        let result = self.cancel_surface_pointers(host, id)?;
        if let Some(s) = self.surfaces.iter_mut().find(|s| s.id == id) {
            s.enabled = false;
        }
        Ok(result)
    }

    /// Cancel every pointer routed through a surface before removing it.
    pub fn remove_surface(
        &mut self,
        host: &mut impl WorldInputHost,
        id: WorldSurfaceId,
    ) -> Result<InputResult, InputError> {
        let result = self.cancel_surface_pointers(host, id)?;
        self.remove_surface_record(id);
        Ok(result)
    }

    fn cancel_surface_pointers(
        &mut self,
        host: &mut impl WorldInputHost,
        id: WorldSurfaceId,
    ) -> Result<InputResult, InputError> {
        let mut result = InputResult::default();
        for (&pointer, entries) in &mut self.hovered {
            if !self.targets.contains_key(&pointer) {
                for &(_, instance, mut event) in
                    entries.iter().filter(|(surface, _, _)| *surface == id)
                {
                    event.phase = PointerPhase::Cancel;
                    event.buttons = crate::PointerButtons::default();
                    result = result.merge(host.dispatch_pointer(instance, event)?);
                }
            }
            entries.retain(|(surface, _, _)| *surface != id);
        }
        self.hovered.retain(|_, entries| !entries.is_empty());
        let pointers: Vec<_> = self
            .targets
            .iter()
            .filter_map(|(&pointer, state)| (state.surface == id).then_some((pointer, *state)))
            .collect();
        for (pointer, state) in pointers {
            if let Some(surface) = self.surface(id) {
                let event = PointerEvent {
                    id: pointer,
                    kind: state.kind,
                    phase: PointerPhase::Cancel,
                    x: state.last_x,
                    y: state.last_y,
                    button: state.button,
                    buttons: crate::PointerButtons::default(),
                    pressure: None,
                };
                result = result.merge(host.dispatch_pointer(surface.instance, event)?);
            }
            self.targets.remove(&pointer);
            self.captures.remove(&pointer);
        }
        Ok(result)
    }

    pub fn clear(&mut self, host: &mut impl WorldInputHost) -> Result<InputResult, InputError> {
        let ids: Vec<_> = self.surfaces.iter().map(|s| s.id).collect();
        let mut result = InputResult::default();
        for id in ids {
            result = result.merge(self.remove_surface(host, id)?);
        }
        self.targets.clear();
        self.captures.clear();
        Ok(result)
    }

    fn remove_surface_record(&mut self, id: WorldSurfaceId) {
        self.surfaces.retain(|s| s.id != id);
        self.targets.retain(|_, p| p.surface != id);
        self.captures.retain(|_, s| *s != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MouseButton, PointerButtons, PointerKind};

    fn ray(x: f32, y: f32) -> Ray {
        Ray::new(Vec3::new(x, y, 2.0), Vec3::new(0.0, 0.0, -1.0)).unwrap()
    }
    fn surface(id: u64, instance: u64, z: f32) -> WorldSurface {
        WorldSurface::new(
            id,
            instance,
            Quad::xy(Vec3::new(0.0, 0.0, z), 2.0, 2.0),
            100.0,
            100.0,
        )
    }
    fn pointer(id: u64, phase: PointerPhase) -> PointerEvent {
        PointerEvent {
            id,
            kind: PointerKind::Mouse,
            phase,
            x: 0.0,
            y: 0.0,
            button: Some(MouseButton::Left),
            buttons: PointerButtons::default(),
            pressure: None,
        }
    }

    #[derive(Default)]
    struct Host {
        events: Vec<(u64, PointerEvent)>,
        captures: HashMap<(u64, u64), bool>,
        consumed_by: std::collections::HashSet<u64>,
    }
    impl WorldInputHost for Host {
        fn dispatch_pointer(
            &mut self,
            instance: u64,
            event: PointerEvent,
        ) -> Result<InputResult, InputError> {
            self.events.push((instance, event));
            Ok(InputResult {
                consumed: self.consumed_by.contains(&instance),
                needs_paint: false,
                jobs_pending: false,
            })
        }
        fn has_pointer_capture(&mut self, instance: u64, pointer: u64) -> bool {
            self.captures
                .get(&(instance, pointer))
                .copied()
                .unwrap_or(false)
        }
    }

    #[test]
    fn affine_uv_mapping_supports_atlas_and_flip() {
        let uv = UvTransform::new([0.25, 0.5], [0.5, 0.0], [0.0, -0.5]);
        assert_eq!(uv.map(1.0, 1.0), [0.75, 0.0]);
    }
    #[test]
    fn quad_intersection_returns_local_coordinates() {
        let q = Quad::xy(Vec3::default(), 2.0, 2.0);
        let h = q.intersect(ray(0.5, -0.25)).unwrap();
        assert!((h.u - 0.75).abs() < 1e-5);
        assert!((h.v - 0.625).abs() < 1e-5);
    }
    #[test]
    fn nearer_quad_occludes_farther_surface() {
        let mut r = WorldRouter::new();
        r.add_surface(surface(1, 10, 0.0));
        r.add_surface(surface(2, 20, 0.5));
        let mut host = Host::default();
        r.dispatch_ray(&mut host, ray(0.0, 0.0), pointer(1, PointerPhase::Down))
            .unwrap();
        assert_eq!(host.events[0].0, 20);
    }
    #[test]
    fn captures_remain_on_origin_surface_when_ray_crosses_another() {
        let mut r = WorldRouter::new();
        let mut a = surface(1, 10, 0.0);
        a.quad = Quad::xy(Vec3::new(-0.5, 0.0, 0.0), 1.0, 1.0);
        let mut b = surface(2, 20, 0.5);
        b.quad = Quad::xy(Vec3::new(0.5, 0.0, 0.5), 1.0, 1.0);
        r.add_surface(a);
        r.add_surface(b);
        let mut host = Host::default();
        host.captures.insert((10, 7), true);
        r.dispatch_ray(&mut host, ray(-0.5, 0.0), pointer(7, PointerPhase::Down))
            .unwrap();
        r.dispatch_ray(&mut host, ray(0.5, 0.0), pointer(7, PointerPhase::Move))
            .unwrap();
        assert_eq!(host.events[0].0, 10);
        assert_eq!(host.events[1].0, 10);
    }
    #[test]
    fn removing_surface_cancels_active_pointers() {
        let mut r = WorldRouter::new();
        r.add_surface(surface(1, 10, 0.0));
        let mut host = Host::default();
        r.dispatch_ray(&mut host, ray(0.0, 0.0), pointer(8, PointerPhase::Down))
            .unwrap();
        r.remove_surface(&mut host, 1).unwrap();
        assert_eq!(host.events.last().unwrap().1.phase, PointerPhase::Cancel);
        assert!(r.targets.is_empty());
    }

    #[test]
    fn transformed_uv_scales_from_physical_to_logical_pixels() {
        let mut s = surface(1, 10, 0.0);
        s.set_resolution([400, 200], [2.0, 2.0]);
        s.uv_transform = UvTransform::vertical_flip();
        assert_eq!(s.uv_to_logical([0.25, 0.2]), [50.0, 80.0]);
        s.uv_transform = UvTransform::new([0.25, 0.0], [0.0, 1.0], [1.0, 0.0]);
        assert_eq!(s.uv_to_logical([0.5, 0.25]), [100.0, 50.0]);
    }

    #[test]
    fn ray_plane_intersection_handles_parallel_and_behind_rays() {
        assert_eq!(
            ray(0.0, 0.0)
                .intersect_plane(Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 1.0))
                .unwrap()
                .0,
            2.0
        );
        let parallel = Ray::new(Vec3::default(), Vec3::new(1.0, 0.0, 0.0)).unwrap();
        assert!(
            parallel
                .intersect_plane(Vec3::default(), Vec3::new(0.0, 0.0, 1.0))
                .is_none()
        );
        let away = Ray::new(Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.0, 0.0, 1.0)).unwrap();
        assert!(
            away.intersect_plane(Vec3::default(), Vec3::new(0.0, 0.0, 1.0))
                .is_none()
        );
    }

    #[test]
    fn host_ordered_hits_route_until_consumed_and_skip_duplicate_surface() {
        let mut r = WorldRouter::new();
        r.add_surface(surface(1, 10, 0.0));
        r.add_surface(surface(2, 20, 0.0));
        let mut host = Host::default();
        host.consumed_by.insert(20);
        let hits = [
            WorldUvHit {
                surface: 1,
                uv: [0.25, 0.25],
            },
            WorldUvHit {
                surface: 1,
                uv: [0.5, 0.5],
            },
            WorldUvHit {
                surface: 2,
                uv: [0.75, 0.5],
            },
        ];
        r.dispatch_hits(&mut host, &hits, pointer(12, PointerPhase::Down))
            .unwrap();
        assert_eq!(
            host.events.iter().map(|e| e.0).collect::<Vec<_>>(),
            [10, 10, 20]
        );
        assert_eq!(host.events[1].1.phase, PointerPhase::Cancel);
        assert_eq!((host.events[0].1.x, host.events[0].1.y), (25.0, 25.0));
    }

    #[test]
    fn captured_ray_miss_keeps_last_coordinates_and_uncaptured_up_miss_is_suppressed() {
        let mut r = WorldRouter::new();
        r.add_surface(surface(1, 10, 0.0));
        let mut host = Host::default();
        host.captures.insert((10, 4), true);
        r.dispatch_ray(&mut host, ray(0.0, 0.0), pointer(4, PointerPhase::Down))
            .unwrap();
        let before = host.events.len();
        let miss = Ray::new(Vec3::new(0.0, 0.0, 2.0), Vec3::new(1.0, 0.0, 0.0)).unwrap();
        r.dispatch_ray(&mut host, miss, pointer(4, PointerPhase::Move))
            .unwrap();
        assert_eq!(host.events[before].1.x, 50.0);
        r.dispatch_ray(&mut host, miss, pointer(99, PointerPhase::Up))
            .unwrap();
        assert_eq!(host.events.len(), before + 1);
    }

    #[test]
    fn missed_uv_does_not_transform_twice_or_activate_on_release() {
        let mut router = WorldRouter::new();
        let mut s = surface(1, 10, 0.);
        s.uv_transform = UvTransform::vertical_flip();
        router.add_surface(s);
        let mut host = Host::default();
        host.captures.insert((10, 42), true);
        router
            .dispatch_hits(
                &mut host,
                &[WorldUvHit {
                    surface: 1,
                    uv: [0.1, 0.2],
                }],
                pointer(42, PointerPhase::Down),
            )
            .unwrap();
        router
            .dispatch_hits(&mut host, &[], pointer(42, PointerPhase::Move))
            .unwrap();
        assert_eq!(host.events[1].1.y, 80.);
        router
            .dispatch_hits(&mut host, &[], pointer(42, PointerPhase::Up))
            .unwrap();
        assert!(host.events[2].1.x < 0.);
        assert!(router.targets.is_empty());
    }

    #[test]
    fn disabled_surface_cancels_pointer_then_reenable_routes_again() {
        let mut r = WorldRouter::new();
        r.add_surface(surface(1, 10, 0.0));
        let mut host = Host::default();
        r.dispatch_ray(&mut host, ray(0.0, 0.0), pointer(8, PointerPhase::Down))
            .unwrap();
        r.set_surface_enabled(&mut host, 1, false).unwrap();
        assert_eq!(host.events.last().unwrap().1.phase, PointerPhase::Cancel);
        r.set_surface_enabled(&mut host, 1, true).unwrap();
        r.dispatch_ray(&mut host, ray(0.0, 0.0), pointer(9, PointerPhase::Down))
            .unwrap();
        assert_eq!(host.events.last().unwrap().1.id, 9);
    }

    #[test]
    fn shared_instance_surfaces_keep_independent_pointer_surface_capture() {
        let mut r = WorldRouter::new();
        let mut left = surface(1, 10, 0.0);
        left.quad = Quad::xy(Vec3::new(-0.5, 0.0, 0.0), 1.0, 1.0);
        let mut right = surface(2, 10, 0.0);
        right.quad = Quad::xy(Vec3::new(0.5, 0.0, 0.0), 1.0, 1.0);
        r.add_surface(left);
        r.add_surface(right);
        let mut host = Host::default();
        host.captures.insert((10, 31), true);
        host.captures.insert((10, 32), true);
        r.dispatch_ray(&mut host, ray(-0.5, 0.0), pointer(31, PointerPhase::Down))
            .unwrap();
        r.dispatch_ray(&mut host, ray(0.5, 0.0), pointer(32, PointerPhase::Down))
            .unwrap();
        assert_eq!(r.captures.get(&31), Some(&1));
        assert_eq!(r.captures.get(&32), Some(&2));
        r.dispatch_ray(&mut host, ray(0.5, 0.0), pointer(31, PointerPhase::Move))
            .unwrap();
        assert_eq!(host.events.last().unwrap().0, 10);
        assert_eq!(r.targets.get(&31).unwrap().surface, 1);
    }
}
