#![warn(missing_docs)]
//! The shape of an optical component: its faces and where they end, in frames.
//!
//! A node's properties (curvatures, thickness, optic shape, ...) are what a user enters; the node
//! derives a [`Geometry`] from them (see
//! [`OpticNode::create_geometry`](crate::core_optics::OpticNode::create_geometry)), stated
//! relative to the node.
//! Moved to where the node sits (see [`Geometry::move_by`]), the same geometry is what rays are
//! traced against. The node type thereby acts as a preset: a lens is a [`Geometry::singlet`] whose
//! parameters are the lens's properties.
//!
//! A component is a single surface ([`Geometry::Surface`]) or one of the kinds of solid enclosing a
//! volume of material. Every kind is described in a file of its own and answers what
//! [`GeometryKind`] asks; [`Geometry::kind`] is the one place that tells the kinds apart.

use nalgebra::{Point3, Vector3};
use num_traits::Zero;
use uom::si::f64::{Angle, Energy, Length};

use uuid::Uuid;

use crate::{
    analyzers::propagation_strategy::{MissedSurfaceStrategy, PropagationStrategy},
    apertures::Outline,
    coatings::Coating,
    core_optics::{
        hit_map::rays_hit_map::HitPoint, optic_surface::OpticSurface, surface_effect::SurfaceEffect,
    },
    error::{OpmResult, OpossumError},
    geometry::{
        Assembly, Extruded, Face, FaceIndex, ParametricSolid, Rim, Side, SurfaceShape, body::Body,
    },
    light::{LightAmount, LossCause, LostLight, Ray, Rays, SurfaceOutcome, rays::ReflectedPart},
    material::Material,
    properties::proptype::AssetRef,
    utils::geom_transformation::Isometry,
};

/// The shape of an optical component, with the optic surface of every face.
#[derive(Debug, Clone, PartialEq)]
pub enum Geometry {
    /// A single surface without thickness, such as a thin mirror, a grating or a detector.
    Surface(Box<SurfaceGeometry>),
    /// Two faces capping a profile extruded along an axis: lens, cylindric lens, wedge, plate.
    Extruded(Box<Extruded>),
    /// A solid bounded by several faces: the intersection of the inner sides of all of them.
    Parametric(Box<ParametricSolid>),
    /// Several solids, each with its own material, sharing interfaces.
    Assembly(Box<Assembly>),
}

impl Geometry {
    /// A spherical singlet lens: two spherical (or flat) faces a center thickness apart.
    ///
    /// # Arguments
    ///
    /// * `front_radius` - radius of curvature of the front face; infinite for a flat face.
    /// * `rear_radius` - radius of curvature of the rear face; infinite for a flat face.
    /// * `center_thickness` - distance between the two vertices.
    /// * `outline` - the transversal extent (optic shape).
    /// * `material` - the material of the lens, embedded or still referenced.
    ///
    /// # Errors
    ///
    /// This function returns an error if the center thickness is not finite or if a face is curved
    /// too tightly to reach the edge of the outline.
    pub fn singlet(
        front_radius: Length,
        rear_radius: Length,
        center_thickness: Length,
        outline: Outline,
        material: impl Into<AssetRef<Material>>,
    ) -> OpmResult<Self> {
        Self::two_faced(
            SurfaceShape::spherical(front_radius)?,
            SurfaceShape::spherical(rear_radius)?,
            Isometry::new_along_z(center_thickness)?,
            outline,
            material.into(),
        )
    }
    /// A cylindrical singlet lens: two cylindrical (or flat) faces a center thickness apart.
    ///
    /// # Arguments
    ///
    /// * `front_radius` - radius of curvature of the front face; infinite for a flat face.
    /// * `rear_radius` - radius of curvature of the rear face; infinite for a flat face.
    /// * `center_thickness` - distance between the two vertices.
    /// * `outline` - the transversal extent (optic shape).
    /// * `material` - the material of the lens, embedded or still referenced.
    ///
    /// # Errors
    ///
    /// This function returns an error if the center thickness is not finite or if a face is curved
    /// too tightly to reach the edge of the outline.
    pub fn cylindrical_singlet(
        front_radius: Length,
        rear_radius: Length,
        center_thickness: Length,
        outline: Outline,
        material: impl Into<AssetRef<Material>>,
    ) -> OpmResult<Self> {
        Self::two_faced(
            SurfaceShape::cylindrical(front_radius)?,
            SurfaceShape::cylindrical(rear_radius)?,
            Isometry::new_along_z(center_thickness)?,
            outline,
            material.into(),
        )
    }
    /// A wedge: two flat faces, the rear one tilted about the local x axis.
    ///
    /// # Arguments
    ///
    /// * `center_thickness` - distance between the two faces on the axis.
    /// * `wedge_angle` - tilt of the rear face.
    /// * `outline` - the transversal extent (optic shape).
    /// * `material` - the material of the wedge, embedded or still referenced.
    ///
    /// # Errors
    ///
    /// This function returns an error if the center thickness or the angle is not finite.
    pub fn wedge(
        center_thickness: Length,
        wedge_angle: Angle,
        outline: Outline,
        material: impl Into<AssetRef<Material>>,
    ) -> OpmResult<Self> {
        let tilt = Isometry::new(
            Point3::origin(),
            Point3::new(wedge_angle, Angle::zero(), Angle::zero()),
        )?;
        Self::two_faced(
            SurfaceShape::Plane,
            SurfaceShape::Plane,
            Isometry::new_along_z(center_thickness)?.append(&tilt),
            outline,
            material.into(),
        )
    }
    /// A single surface.
    ///
    /// # Arguments
    ///
    /// * `axis` - the frame of the outline relative to the node; its z axis is the direction the
    ///   outline is projected along. The identity for a surface used along its own axis.
    /// * `shape` - the shape of the surface.
    /// * `vertex` - position and orientation of its vertex, stated in the `axis` frame.
    /// * `outline` - its transversal extent in the xy plane of the `axis` frame, or `None` for an
    ///   unbounded (virtual) surface.
    ///
    /// # Errors
    ///
    /// This function returns an error if the surface is curved too tightly to reach the edge of the
    /// outline.
    pub fn surface(
        axis: Isometry,
        shape: SurfaceShape,
        vertex: Isometry,
        outline: Option<Outline>,
    ) -> OpmResult<Self> {
        Ok(Self::Surface(Box::new(SurfaceGeometry::new(
            axis,
            shape,
            vertex,
            outline,
            SurfaceExtent::Edge,
        )?)))
    }
    /// A detector: a surface at the node that records the light within its outline and lets all
    /// of it pass (see [`SurfaceExtent::Window`]).
    ///
    /// # Arguments
    ///
    /// * `shape` - the shape of the surface the light is recorded on.
    /// * `outline` - the window the light is recorded within, or `None` to record all of it.
    ///
    /// # Errors
    ///
    /// See [`Geometry::surface`].
    pub fn detector(shape: SurfaceShape, outline: Option<Outline>) -> OpmResult<Self> {
        Ok(Self::Surface(Box::new(SurfaceGeometry::new(
            Isometry::identity(),
            shape,
            Isometry::identity(),
            outline,
            SurfaceExtent::Window,
        )?)))
    }
    /// A flat surface at the node itself.
    ///
    /// # Arguments
    ///
    /// * `outline` - its transversal extent, or `None` for an unbounded (virtual) surface.
    #[must_use]
    pub fn plane(outline: Option<Outline>) -> Self {
        // A plane reaches every outline, so nothing is left to check.
        Self::Surface(Box::new(SurfaceGeometry {
            surface: Face::new(SurfaceShape::Plane, Isometry::identity()).into(),
            extent: outline.map_or(SurfaceExtent::Open, |outline| {
                SurfaceExtent::Edge(Rim::new(outline, Isometry::identity()))
            }),
        }))
    }
    /// An extruded solid along the node's own axis whose front vertex sits at the node.
    ///
    /// # Arguments
    ///
    /// * `front` - the shape of the front face.
    /// * `rear` - the shape of the rear face.
    /// * `rear_vertex` - position and orientation of the rear face's vertex relative to the node.
    /// * `outline` - the transversal extent (optic shape).
    /// * `material` - the material between the two faces.
    ///
    /// # Errors
    ///
    /// See [`Extruded::new`].
    fn two_faced(
        front: SurfaceShape,
        rear: SurfaceShape,
        rear_vertex: Isometry,
        outline: Outline,
        material: AssetRef<Material>,
    ) -> OpmResult<Self> {
        Ok(Self::Extruded(Box::new(Extruded::new(
            Isometry::identity(),
            Face::new(front, Isometry::identity()),
            Face::new(rear, rear_vertex),
            outline,
            material,
        )?)))
    }
    /// Move this geometry by an isometry, such as the placement of its node.
    ///
    /// Every face and every rim is moved; the geometry is the same thing at another place.
    ///
    /// # Arguments
    ///
    /// * `by` - the frame this geometry is stated in, given in the frame it is moved to.
    pub fn move_by(&mut self, by: &Isometry) {
        self.kind_mut().move_by(by);
    }
    /// Return the kind of geometry this is, as the one thing every question is asked of.
    #[must_use]
    pub fn kind(&self) -> &dyn GeometryKind {
        match self {
            Self::Surface(surface) => &**surface,
            Self::Extruded(extruded) => &**extruded,
            Self::Parametric(parametric) => &**parametric,
            Self::Assembly(assembly) => &**assembly,
        }
    }
    /// Return the kind of geometry this is, as [`Geometry::kind`] does, mutably.
    pub fn kind_mut(&mut self) -> &mut dyn GeometryKind {
        match self {
            Self::Surface(surface) => &mut **surface,
            Self::Extruded(extruded) => &mut **extruded,
            Self::Parametric(parametric) => &mut **parametric,
            Self::Assembly(assembly) => &mut **assembly,
        }
    }
    /// Return the face with the given number (see [`GeometryKind::surface`]).
    #[must_use]
    pub fn face(&self, face: FaceIndex) -> Option<&Face> {
        self.kind().surface(face).map(OpticSurface::face)
    }
    /// Return the frame in which the optical axis enters this geometry through one of its faces:
    /// at the vertex of the face, along its normal into the solid.
    ///
    /// The positioning places a node on the axis by this frame, so a solid entered through its
    /// rear face, as an inverted node is, stands turned around.
    ///
    /// # Arguments
    ///
    /// * `face` - the number of the face the axis enters through.
    ///
    /// # Returns
    ///
    /// The frame of the face, turned about its y axis if the solid lies in front of the face; or
    /// `None` for a single surface, which has no inside to enter, or if there is no such face.
    #[must_use]
    pub fn axis_entrance_frame(&self, face: FaceIndex) -> Option<Isometry> {
        let side = self.kind().as_body()?.side(face)?;
        let frame = *self.face(face)?.frame();
        Some(match side {
            Side::Behind => frame,
            Side::InFront => frame.append(&Isometry::new_from_view(
                Point3::origin(),
                -Vector3::z(),
                Vector3::y(),
            )),
        })
    }
    /// Return every optic surface of this geometry with the number of its face, in the order the
    /// faces are numbered.
    pub fn surfaces(&self) -> impl Iterator<Item = (FaceIndex, &OpticSurface)> {
        let kind = self.kind();
        (0..kind.face_count())
            .map(FaceIndex::new)
            .filter_map(move |face| Some((face, kind.surface(face)?)))
    }
    /// Return where a ray meets one face of this geometry.
    ///
    /// The ray meets the unbounded surface of the face (see [`Face::intersect`]), and the point
    /// counts only where the face reaches (see [`GeometryKind::includes`]). A hit in a bore holds
    /// no material and is not recorded (see [`GeometryKind::bored_rim`]).
    ///
    /// # Arguments
    ///
    /// * `face` - the number of the face.
    /// * `ray` - the ray, in the frame this geometry is stated in.
    ///
    /// # Returns
    ///
    /// The hit; or `None` if there is no such face, if the ray misses its surface or if it meets
    /// the surface beyond the edge of the face.
    #[must_use]
    pub fn intersect(&self, face: FaceIndex, ray: &Ray) -> Option<SurfaceHit> {
        let kind = self.kind();
        let surface = kind.surface(face)?.face();
        let (point, normal) = surface.intersect(ray)?;
        let on_material = !kind.bored_rim(face).is_some_and(|rim| rim.in_bore(&point));
        kind.includes(face, &point).then(|| SurfaceHit {
            point,
            normal,
            local_point: surface.frame().inverse_transform_point(&point),
            on_material,
            recorded: on_material && kind.window().is_none_or(|window| window.contains(&point)),
        })
    }
}

impl Geometry {
    /// Return the optic surface of one face, mutably.
    ///
    /// # Errors
    ///
    /// This function returns an error if there is no such face.
    fn surface_of_mut(&mut self, face: FaceIndex) -> OpmResult<&mut OpticSurface> {
        self.kind_mut()
            .surface_mut(face)
            .ok_or_else(|| OpossumError::Analysis(format!("there is no face {face}")))
    }
    /// Let the surface of one face of this component act on a bundle of rays.
    ///
    /// The geometry answers where each valid ray hits the face (see [`Geometry::intersect`]). A ray
    /// that misses it follows the missed surface strategy. At a hit, the effect acts on the ray (see
    /// [`SurfaceEffect::act_at`]), and the surface records the hit in its hit map. Which of the two
    /// parts is the intended beam is recorded on both (see [`ReflectedPart`]). The coating of the
    /// surface is built once for the whole bundle. A ray in a bore passes untouched, whatever the
    /// missed surface strategy, unless the effect acts there as well (see
    /// [`SurfaceEffect::acts_in_bores`]). Each ray and each reflected part adds to its path what
    /// became of it here (see [`SurfaceOutcome`]).
    ///
    /// # Arguments
    ///
    /// * `face` - the number of the face.
    /// * `rays` - the bundle. Its rays are moved to the surface and continue as the transmitted part;
    ///   a ray passing a bore untouched stays where it was.
    /// * `effect` - what the surface does to a ray that hits it.
    /// * `part` - what the reflected part is to the bundle.
    /// * `missed` - what happens to a ray that misses the surface.
    ///
    /// # Returns
    ///
    /// - The bundle of reflected parts. Where that is the intended beam, it also holds the rays the
    ///   surface stopped (see [`ReflectedPart::record_stop`]).
    /// - The light of the beam that arrived at the surface and how much of it was lost there: a ray
    ///   that misses the surface is [`LossCause::Missed`]. A ray the effect sends nothing back for
    ///   is [`LossCause::TotallyReflected`] if it goes on, and [`LossCause::Stopped`] if it does not.
    ///   Each ray counts with its energy on arrival. The geometry does not warn about it: only the
    ///   node knows where the light was lost (see
    ///   [`OpticNodeExt::warn_about_lost_light`](crate::core_optics::OpticNodeExt::warn_about_lost_light)).
    ///
    /// # Errors
    ///
    /// This function returns an error if there is no such face, if its coating cannot be built, if
    /// the effect fails for a ray or if a hit cannot be recorded.
    pub fn interact_with_rays(
        &mut self,
        face: FaceIndex,
        rays: &mut Rays,
        effect: &dyn SurfaceEffect,
        part: ReflectedPart,
        missed: MissedSurfaceStrategy,
    ) -> OpmResult<(Rays, LostLight)> {
        let coating = Box::<dyn Coating>::try_from(self.surface_of_mut(face)?.coating())?;
        let uuid = rays.uuid();
        let mut lost = LostLight::default();
        let mut reflected_rays = Rays::with_capacity(rays.nr_of_rays(false));
        // The hits are recorded once the geometry has answered for every ray.
        let mut hit_points = Vec::new();
        for ray in rays.iter_mut().filter(|ray| ray.valid()) {
            let arriving = LightAmount::in_beam(ray);
            lost.add_arrived(arriving);
            let Some(surface_hit) = self.intersect(face, ray) else {
                ray.record_surface_outcome(SurfaceOutcome::Passed);
                missed.apply_to(ray);
                lost.add_lost(LossCause::Missed, arriving);
                part.record_stop(ray, &mut reflected_rays);
                continue;
            };
            if !surface_hit.is_acted_on_by(effect) {
                ray.record_surface_outcome(SurfaceOutcome::Passed);
                continue;
            }
            // a hit stands in the tubes the light arrived in, before this surface parts them
            let source = ray.source().cloned();
            let (reflected, hit_point) = effect.act_at(ray, &surface_hit, coating.as_ref())?;
            if let Some(mut reflected) = reflected {
                ray.record_surface_outcome(SurfaceOutcome::Transmitted);
                reflected.record_surface_outcome(SurfaceOutcome::Reflected);
                part.record_split(ray, &mut reflected);
                reflected_rays.add_ray(reflected);
            } else {
                // total reflection sends back the ray itself
                ray.record_surface_outcome(SurfaceOutcome::Reflected);
                let cause = if ray.valid() {
                    LossCause::TotallyReflected
                } else {
                    LossCause::Stopped
                };
                lost.add_lost(cause, arriving);
                part.record_stop(ray, &mut reflected_rays);
            }
            if let Some(hit_point) = hit_point {
                hit_points.push((hit_point, ray.number_of_bounces(), source));
            }
        }
        let surface = self.surface_of_mut(face)?;
        for (hit_point, bounces, source) in hit_points {
            surface.add_to_hit_map(hit_point, bounces, uuid, source.as_ref())?;
        }
        part.link_bundles(rays, &mut reflected_rays);
        Ok((reflected_rays, lost))
    }
    /// Let the surface of one face of this component act on the bundles of an analysis (see
    /// [`Geometry::interact`](crate::geometry::Geometry)).
    ///
    /// After each bundle, the analysis does what it does at a surface (see
    /// [`PropagationStrategy::on_surface_interaction`]). Then the ghosts the surface kept from
    /// the last pass for this one (see [`PropagationStrategy::take_ghosts`]) are appended to the
    /// bundles: they leave the surface without acting on it again.
    ///
    /// # Arguments
    ///
    /// * `face` - the number of the face.
    /// * `bundles` - the bundles of the analysis.
    /// * `effect` - what the surface does to a ray that hits it.
    /// * `part` - what the reflected part is to each bundle.
    /// * `node` - the node of this component, which the reflected bundles originate from.
    /// * `strategy` - the analysis.
    ///
    /// # Returns
    ///
    /// The light of the beam that arrived at the surface and how much of it was lost there, added
    /// up over the bundles (see [`Geometry::interact_with_rays`]). What the analysis dropped at
    /// the surface counts as [`LossCause::BelowThreshold`].
    ///
    /// # Errors
    ///
    /// This function returns an error if there is no such face, if the interaction fails or if the
    /// analysis fails at the surface (e.g. in its fluence evaluation).
    pub fn propagate_rays(
        &mut self,
        face: FaceIndex,
        bundles: &mut Vec<Rays>,
        effect: &dyn SurfaceEffect,
        part: ReflectedPart,
        node: Uuid,
        strategy: &dyn PropagationStrategy,
    ) -> OpmResult<LostLight> {
        let missed = strategy.missed_surface_strategy();
        let ghosts = strategy.take_ghosts(self.surface_of_mut(face)?);
        let mut lost = LostLight::default();
        for rays in &mut *bundles {
            let (mut reflected, lost_here) =
                self.interact_with_rays(face, rays, effect, part, missed)?;
            lost += lost_here;
            reflected.set_node_origin_uuid(node);
            let dropped =
                strategy.on_surface_interaction(self.surface_of_mut(face)?, rays, reflected)?;
            lost.add_lost(LossCause::BelowThreshold, dropped);
        }
        bundles.extend(ghosts);
        Ok(lost)
    }
}

/// An unbounded surface made of one face, such as a virtual surface a ray is traced to.
impl From<Face> for Geometry {
    fn from(face: Face) -> Self {
        Self::Surface(Box::new(SurfaceGeometry {
            surface: face.into(),
            extent: SurfaceExtent::Open,
        }))
    }
}

/// Where a ray meets a face of a component (see [`Geometry::intersect`]).
///
/// It holds all that the ray needs to know about the component to act on the hit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceHit {
    point: Point3<Length>,
    normal: Vector3<f64>,
    local_point: Point3<Length>,
    on_material: bool,
    recorded: bool,
}

impl SurfaceHit {
    /// Return where the ray meets the face, in the frame the geometry is stated in.
    #[must_use]
    pub const fn point(&self) -> Point3<Length> {
        self.point
    }
    /// Return the normal of the face at the hit, normalized and pointing against the ray.
    #[must_use]
    pub const fn normal(&self) -> Vector3<f64> {
        self.normal
    }
    /// Return where the ray meets the face, in the frame of the face: what a hit map records and
    /// where a grating measures its phase from.
    #[must_use]
    pub const fn local_point(&self) -> Point3<Length> {
        self.local_point
    }
    /// Return whether the hit lies on the material of the face, rather than in a bore through it
    /// (see [`GeometryKind::bored_rim`]).
    #[must_use]
    pub const fn on_material(&self) -> bool {
        self.on_material
    }
    /// Return whether the hit is recorded: it lies on the material and, on a detector, within its
    /// window (see [`GeometryKind::window`]).
    #[must_use]
    pub const fn recorded(&self) -> bool {
        self.recorded
    }
    /// Return the point the surface records for light of the given energy arriving at this hit,
    /// or `None` if the hit is not recorded (see [`SurfaceHit::recorded`]).
    ///
    /// A surface acting on a ray hands it to its hit map, from which the fluence of the arriving
    /// light is estimated.
    ///
    /// # Errors
    ///
    /// This function returns an error if the energy is negative or not finite.
    pub fn recorded_hit_point(&self, energy: Energy) -> OpmResult<Option<HitPoint>> {
        self.recorded
            .then(|| HitPoint::new(self.local_point, energy))
            .transpose()
    }
    /// Return whether the given effect acts at this hit: on the material, or in a bore if the
    /// effect acts there as well (see [`SurfaceEffect::acts_in_bores`]).
    fn is_acted_on_by(&self, effect: &dyn SurfaceEffect) -> bool {
        self.on_material || effect.acts_in_bores()
    }
}

/// What every kind of geometry answers about its faces, its volume and its placement.
///
/// The faces of a geometry are numbered. What a face means, for instance which one light enters
/// through, is not decided here but by the node using the geometry. Every kind answers each
/// question itself. A new kind is also drawn by `opossum_scene`, whose dispatch over [`Geometry`]
/// stops compiling until it is.
pub trait GeometryKind {
    /// Return the optic surface of the face with the given number.
    ///
    /// # Returns
    ///
    /// The surface, its face in the frame the geometry is stated in, or `None` if there is no such
    /// face.
    fn surface(&self, face: FaceIndex) -> Option<&OpticSurface>;
    /// Return the optic surface of the face with the given number, mutably: for its coating and
    /// what an analysis records there.
    fn surface_mut(&mut self, face: FaceIndex) -> Option<&mut OpticSurface>;
    /// Return the number of faces.
    fn face_count(&self) -> usize;
    /// Return the name of the face with the given number, such as "front surface".
    ///
    /// A node names the property holding the coating and the LIDT of a face after it (see
    /// [`SurfaceConfig`](crate::core_optics::SurfaceConfig)).
    ///
    /// # Returns
    ///
    /// The name, or `None` if there is no such face.
    fn face_name(&self, face: FaceIndex) -> Option<String>;
    /// Return whether a point on the unbounded surface of a face belongs to the component.
    ///
    /// The surface of a face is unbounded: a plane reaches in every direction, a sphere closes on
    /// itself. Which of its points belong to the component is the lateral boundary of the face, and
    /// it depends on the kind: an extruded solid ends at the [`Rim`] of its profile, the faces of a
    /// parametric solid end at each other, a part of an assembly ends where its own solid does. A
    /// ray meets a face where its surface does and this agrees.
    ///
    /// # Arguments
    ///
    /// - `face`: the number of the face the point lies on.
    /// - `point`: a point on the surface of that face, in the frame the geometry is stated in.
    ///
    /// # Returns
    ///
    /// `true` if the face reaches to this point; `false` if the point lies on the surface beyond
    /// the edge of the face, or if there is no such face.
    fn includes(&self, face: FaceIndex, point: &Point3<Length>) -> bool;
    /// Return the rim of a face with a bore through it.
    ///
    /// A bore lies within the component, it only holds no material: light there passes the face
    /// untouched (see [`Geometry::interact_with_rays`]). The face reaches into the bore (see
    /// [`GeometryKind::includes`]), so the optical axis is placed by the edge alone.
    ///
    /// # Arguments
    ///
    /// - `face`: the number of the face.
    ///
    /// # Returns
    ///
    /// The rim, whose outline has the bore; `None` if the face has no bore or if there is no such
    /// face.
    fn bored_rim(&self, face: FaceIndex) -> Option<&Rim>;
    /// Return the window a detector records within, or `None` if all light on its faces is recorded.
    ///
    /// A window is no boundary: light outside it passes the face like light inside, it is just not
    /// recorded (see [`GeometryKind::includes`] for where a face ends).
    fn window(&self) -> Option<&Rim>;
    /// Return the volume this geometry encloses, or `None` for a single surface, which encloses
    /// none.
    fn as_body(&self) -> Option<&dyn Body>;
    /// Return the volume this geometry encloses, as [`GeometryKind::as_body`] does, mutably: for
    /// the inversion a gain model builds or depletes in it.
    fn as_body_mut(&mut self) -> Option<&mut dyn Body>;
    /// Move this geometry by an isometry (see [`Geometry::move_by`]).
    ///
    /// # Arguments
    ///
    /// * `by` - the frame this geometry is stated in, given in the frame it is moved to.
    fn move_by(&mut self, by: &Isometry);
}

/// A single surface without thickness.
///
/// The face is stated in the frame of the geometry. The rim of its extent, if there is one, keeps
/// the axis its outline is extruded along; an off-axis parabola uses it to measure its optic shape
/// parallel to the axis of its parent parabola. An open surface has no rim and so no axis of its
/// own, which is why the axis is already applied to the face.
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceGeometry {
    surface: OpticSurface,
    extent: SurfaceExtent,
}

/// How far a [`SurfaceGeometry`] reaches sideways, and what its rim means for a ray outside it.
#[derive(Debug, Clone, PartialEq)]
pub enum SurfaceExtent {
    /// The surface is unbounded.
    Open,
    /// The component ends at the rim: a ray outside misses it, and the analyzer's missed surface
    /// strategy decides what happens to the ray.
    Edge(Rim),
    /// The rim only bounds what a detector records: a ray outside passes the surface like one
    /// inside, but is not recorded and leaves no hit.
    Window(Rim),
}

impl SurfaceExtent {
    /// Move the rim of this extent, if there is one, by an isometry (see [`Rim::move_by`]).
    fn move_by(&mut self, by: &Isometry) {
        match self {
            Self::Open => {}
            Self::Edge(rim) | Self::Window(rim) => rim.move_by(by),
        }
    }
}

impl SurfaceGeometry {
    /// Create a new [`SurfaceGeometry`].
    ///
    /// # Arguments
    ///
    /// * `axis` - the frame of the outline relative to the node.
    /// * `shape` - the shape of the surface.
    /// * `vertex` - position and orientation of its vertex, stated in the `axis` frame.
    /// * `outline` - its transversal extent, or `None` for an unbounded surface.
    /// * `extent` - what the rim of the outline means for a ray outside it.
    ///
    /// # Errors
    ///
    /// This function returns an error if the surface is curved too tightly to reach the edge of the
    /// outline.
    fn new(
        axis: Isometry,
        shape: SurfaceShape,
        vertex: Isometry,
        outline: Option<Outline>,
        extent: fn(Rim) -> SurfaceExtent,
    ) -> OpmResult<Self> {
        let face = Face::new(shape, axis.append(&vertex));
        if let Some(outline) = &outline {
            face.check_reach(outline.transversal_reach(), "surface")?;
        }
        Ok(Self {
            surface: face.into(),
            extent: outline.map_or(SurfaceExtent::Open, |outline| {
                extent(Rim::new(outline, axis))
            }),
        })
    }
    /// The number of the one face of a surface.
    pub const FACE: FaceIndex = FaceIndex::new(0);
    /// Return how far this surface reaches sideways (see [`SurfaceExtent`]).
    #[must_use]
    pub const fn extent(&self) -> &SurfaceExtent {
        &self.extent
    }
}

/// A surface ends at its edge, if it has one. The window of a detector is no edge: the surface
/// reaches as far as light does.
impl GeometryKind for SurfaceGeometry {
    fn surface(&self, face: FaceIndex) -> Option<&OpticSurface> {
        (face == Self::FACE).then_some(&self.surface)
    }
    fn surface_mut(&mut self, face: FaceIndex) -> Option<&mut OpticSurface> {
        (face == Self::FACE).then_some(&mut self.surface)
    }
    fn face_count(&self) -> usize {
        1
    }
    fn face_name(&self, face: FaceIndex) -> Option<String> {
        (face == Self::FACE).then(|| "surface".into())
    }
    fn includes(&self, face: FaceIndex, point: &Point3<Length>) -> bool {
        GeometryKind::surface(self, face).is_some_and(|surface| match &self.extent {
            SurfaceExtent::Edge(rim) => rim.reaches(surface.face(), point),
            SurfaceExtent::Open | SurfaceExtent::Window(_) => true,
        })
    }
    fn bored_rim(&self, face: FaceIndex) -> Option<&Rim> {
        let rim = match &self.extent {
            SurfaceExtent::Edge(rim) => Some(rim),
            SurfaceExtent::Open | SurfaceExtent::Window(_) => None,
        };
        rim.filter(|rim| face == Self::FACE && rim.outline().bore().is_some())
    }
    fn window(&self) -> Option<&Rim> {
        match &self.extent {
            SurfaceExtent::Window(rim) => Some(rim),
            SurfaceExtent::Open | SurfaceExtent::Edge(_) => None,
        }
    }
    fn as_body(&self) -> Option<&dyn Body> {
        None
    }
    fn as_body_mut(&mut self) -> Option<&mut dyn Body> {
        None
    }
    fn move_by(&mut self, by: &Isometry) {
        self.surface.move_by(by);
        self.extent.move_by(by);
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        analyzers::{GhostFocusConfig, RayTraceConfig},
        apertures::{Bore, CircleShape},
        coatings::{CoatingConstantR, CoatingType, SplittingConfig, SplittingConfigBuilder},
        core_optics::{hit_map::fluence_estimator::FluenceEstimator, surface_effect::Refraction},
        degree,
        distributions::position::Hexapolar,
        gain::Inversion,
        geometry::{Parabola, Part, Side, Sphere},
        joule,
        light::{LightPath, RaySource, SourceSample},
        meter, millimeter, nanometer,
        nodes::ideal_filter::{EdgeFilter, EdgeFilterType, SpectralFilterBuilder},
        percent,
        refractive_index::{RefrIndexConst, RefractiveIndexType, refr_index_vaccuum},
        utils::test_helper::helper::check_logs,
    };
    use approx::assert_abs_diff_eq;
    use nalgebra::Vector3;
    use nalgebra::vector;
    use uom::si::{
        energy::joule,
        f64::{Energy, Time},
        length::millimeter,
    };

    fn circle() -> OpmResult<Outline> {
        Outline::new(CircleShape::new(millimeter!(12.5))?, None)
    }
    /// Return the frame of the face with the given number.
    fn frame_of(geometry: &Geometry, index: FaceIndex) -> OpmResult<Isometry> {
        geometry
            .face(index)
            .map(|face| *face.frame())
            .ok_or_else(|| OpossumError::Other(format!("there is no face {index}")))
    }
    /// A copy of the geometry, moved by the given isometry.
    fn moved_copy(geometry: &Geometry, by: &Isometry) -> Geometry {
        let mut moved = geometry.clone();
        moved.move_by(by);
        moved
    }
    #[test]
    fn a_surface_has_one_face() {
        let plane = Geometry::plane(None);
        assert_eq!(plane.kind().face_count(), 1);
        assert!(plane.face(SurfaceGeometry::FACE).is_some());
        assert!(plane.face(FaceIndex::new(1)).is_none());
    }
    #[test]
    fn a_singlet_has_its_rear_vertex_one_center_thickness_behind_the_front() -> OpmResult<()> {
        let geometry = Geometry::singlet(
            millimeter!(50.0),
            millimeter!(f64::INFINITY),
            millimeter!(5.0),
            circle()?,
            Material::default(),
        )?;
        assert_eq!(geometry.kind().face_count(), 2);
        assert_abs_diff_eq!(
            frame_of(&geometry, Extruded::FRONT)?
                .translation()
                .z
                .get::<millimeter>(),
            0.0
        );
        assert_abs_diff_eq!(
            frame_of(&geometry, Extruded::REAR)?
                .translation()
                .z
                .get::<millimeter>(),
            5.0
        );
        Ok(())
    }
    #[test]
    fn a_wedge_tilts_its_rear_face() -> OpmResult<()> {
        let geometry = Geometry::wedge(
            millimeter!(10.0),
            degree!(5.0),
            circle()?,
            Material::default(),
        )?;
        let normal =
            frame_of(&geometry, Extruded::REAR)?.transform_vector_f64(&nalgebra::Vector3::z());
        assert_abs_diff_eq!(normal.y, -(5.0_f64.to_radians().sin()), epsilon = 1e-12);
        Ok(())
    }
    /// A geometry moved to a node has every face at the node followed by where the face sits in the
    /// geometry, and every rim along with it.
    #[test]
    fn a_moved_geometry_has_every_face_and_rim_at_its_node() -> OpmResult<()> {
        let node_frame = Isometry::new(millimeter!(1.0, -2.0, 30.0), degree!(10.0, 5.0, 0.0))?;
        let axis = Isometry::new(millimeter!(3.0, 0.0, 0.0), degree!(0.0, 90.0, 0.0))?;
        let vertex = Isometry::new_along_z(millimeter!(20.0))?;
        let geometries = [
            Geometry::singlet(
                millimeter!(50.0),
                millimeter!(-80.0),
                millimeter!(5.0),
                circle()?,
                Material::default(),
            )?,
            Geometry::surface(axis, SurfaceShape::Plane, vertex, Some(circle()?))?,
        ];
        for geometry in geometries {
            let moved = moved_copy(&geometry, &node_frame);
            assert_eq!(moved.kind().face_count(), geometry.kind().face_count());
            for index in (0..geometry.kind().face_count()).map(FaceIndex::new) {
                assert_eq!(
                    frame_of(&moved, index)?,
                    node_frame.append(&frame_of(&geometry, index)?)
                );
            }
        }
        // The rim moves along: a point on the moved face 12 mm off its axis is still on it.
        let surface = Geometry::surface(axis, SurfaceShape::Plane, vertex, Some(circle()?))?;
        let point = millimeter!(23.0, 0.0, 12.0);
        assert!(surface.kind().includes(SurfaceGeometry::FACE, &point));
        assert!(
            moved_copy(&surface, &node_frame)
                .kind()
                .includes(SurfaceGeometry::FACE, &node_frame.transform_point(&point))
        );
        Ok(())
    }
    /// Every kind of solid has its faces numbered, encloses a volume that holds an inversion and
    /// moves its faces along; a single surface encloses none.
    #[test]
    fn every_kind_of_solid_numbers_its_faces_and_encloses_a_volume() -> OpmResult<()> {
        let parametric = Geometry::Parametric(Box::new(ParametricSolid::new(
            vec![(
                Face::new(SurfaceShape::Plane, Isometry::identity()),
                Side::Behind,
            )],
            Material::from(&RefrIndexConst::new(1.5)?),
        )?));
        let part = Part::new(&Isometry::identity(), parametric.clone())?;
        let assembly = Geometry::Assembly(Box::new(Assembly::new(vec![part], vec![])?));
        let frame = Isometry::new(millimeter!(1.0, -2.0, 30.0), degree!(10.0, 5.0, 0.0))?;
        for mut geometry in [parametric, assembly] {
            assert_eq!(geometry.kind().face_count(), 1);
            assert_eq!(
                geometry.kind().face_name(FaceIndex::new(0)).as_deref(),
                Some("surface 1")
            );
            assert!(geometry.kind().face_name(FaceIndex::new(1)).is_none());
            geometry
                .surface_of_mut(FaceIndex::new(0))?
                .set_coating(CoatingType::Fresnel);
            assert!(matches!(
                geometry
                    .kind()
                    .surface(FaceIndex::new(0))
                    .map(OpticSurface::coating),
                Some(CoatingType::Fresnel)
            ));
            assert!(geometry.kind().as_body().is_some());
            assert_eq!(
                frame_of(&moved_copy(&geometry, &frame), FaceIndex::new(0))?,
                frame.append(&frame_of(&geometry, FaceIndex::new(0))?)
            );
            let body = geometry
                .kind_mut()
                .as_body_mut()
                .ok_or_else(|| OpossumError::Other("the solid encloses no volume".into()))?;
            *body.inversion_mut() = Some(Inversion::Uniform(1.0));
            assert_eq!(
                geometry.kind().as_body().and_then(Body::inversion),
                Some(&Inversion::Uniform(1.0))
            );
        }
        assert!(Geometry::plane(None).kind_mut().as_body_mut().is_none());
        Ok(())
    }
    /// A curved face has to reach as far out as the outline it is bounded by; a sphere or a
    /// cylinder ends at its radius of curvature. Exactly reaching it (a hemisphere) is still a shape.
    #[test]
    fn an_outline_beyond_the_curvature_is_rejected() -> OpmResult<()> {
        let flat = millimeter!(f64::INFINITY);
        for radius in [10.0, -10.0] {
            let curved = millimeter!(radius);
            for (front, rear) in [(curved, flat), (flat, curved)] {
                let error = Geometry::singlet(
                    front,
                    rear,
                    millimeter!(5.0),
                    circle()?,
                    Material::default(),
                )
                .expect_err("a curvature tighter than the outline was accepted");
                assert!(error.to_string().contains("does not reach"), "{error}");
            }
            assert!(
                Geometry::cylindrical_singlet(
                    curved,
                    flat,
                    millimeter!(5.0),
                    circle()?,
                    Material::default()
                )
                .is_err()
            );
            let mirror = |outline| {
                Geometry::surface(
                    Isometry::identity(),
                    SurfaceShape::spherical(curved)?,
                    Isometry::identity(),
                    outline,
                )
            };
            assert!(mirror(Some(circle()?)).is_err());
            // An unbounded surface has no edge to reach.
            assert!(mirror(None).is_ok());
        }
        assert!(
            Geometry::singlet(
                millimeter!(12.5),
                flat,
                millimeter!(5.0),
                circle()?,
                Material::default()
            )
            .is_ok()
        );
        // A parabola opens without end, so even a short focal length reaches any edge.
        let parabola = SurfaceShape::Parabola(Parabola::new(millimeter!(1.0))?);
        assert!(
            Geometry::surface(
                Isometry::identity(),
                parabola,
                Isometry::identity(),
                Some(circle()?)
            )
            .is_ok()
        );
        Ok(())
    }
    /// A surface with a cross section ends at its edge, which is measured across the axis the cross
    /// section is extruded along: here the node's x axis, so the circle lies in the node's yz plane.
    #[test]
    fn a_surface_ends_at_its_edge_across_its_axis() -> OpmResult<()> {
        let axis = Isometry::new(millimeter!(3.0, 0.0, 0.0), degree!(0.0, 90.0, 0.0))?;
        let vertex = Isometry::new_along_z(millimeter!(20.0))?;
        let geometry = Geometry::surface(axis, SurfaceShape::Plane, vertex, Some(circle()?))?;
        assert_eq!(
            frame_of(&geometry, SurfaceGeometry::FACE)?,
            axis.append(&vertex)
        );
        for ((x, y, z), included) in [
            ((23.0, 0.0, 0.0), true),
            ((23.0, 0.0, 12.0), true),
            ((23.0, 12.0, 0.0), true),
            ((23.0, 0.0, 13.0), false),
            ((23.0, -13.0, 0.0), false),
        ] {
            assert_eq!(
                geometry
                    .kind()
                    .includes(SurfaceGeometry::FACE, &millimeter!(x, y, z)),
                included,
                "({x}, {y}, {z})"
            );
        }
        assert!(geometry.kind().window().is_none());
        Ok(())
    }
    /// Without a cross section there is nothing to end at, but the face is still stated in the axis
    /// frame.
    #[test]
    fn an_unbounded_surface_is_placed_along_its_axis() -> OpmResult<()> {
        let axis = Isometry::new(millimeter!(3.0, 0.0, 0.0), degree!(0.0, 90.0, 0.0))?;
        let vertex = Isometry::new_along_z(millimeter!(20.0))?;
        let geometry = Geometry::surface(axis, SurfaceShape::Plane, vertex, None)?;
        assert_eq!(
            frame_of(&geometry, SurfaceGeometry::FACE)?,
            axis.append(&vertex)
        );
        assert!(
            geometry
                .kind()
                .includes(SurfaceGeometry::FACE, &millimeter!(23.0, 1000.0, 1000.0))
        );
        assert!(geometry.kind().window().is_none());
        Ok(())
    }
    /// A detector's cross section is a window: light outside it still passes, it is just not recorded.
    #[test]
    fn a_detector_bounds_its_window_not_its_edge() -> OpmResult<()> {
        let far = millimeter!(1000.0, 1000.0, 0.0);
        let bounded = Geometry::detector(SurfaceShape::Plane, Some(circle()?))?;
        assert_eq!(
            bounded.kind().window(),
            Some(&Rim::new(circle()?, Isometry::identity()))
        );
        assert!(bounded.kind().includes(SurfaceGeometry::FACE, &far));
        let open = Geometry::detector(SurfaceShape::Plane, None)?;
        assert!(open.kind().window().is_none());
        assert!(open.kind().includes(SurfaceGeometry::FACE, &far));
        Ok(())
    }
    /// A surface without a cross section is unbounded, a bounded surface ends at its edge and an
    /// extruded solid at the rim of its profile, stated along the extrusion axis.
    #[test]
    fn only_a_geometry_with_a_cross_section_ends_sideways() -> OpmResult<()> {
        // A point 5 mm and a point a meter off the axis, on the face at the given distance along it.
        let bounded = |geometry: Geometry, along_axis: f64| {
            (
                geometry
                    .kind()
                    .includes(FaceIndex::new(0), &millimeter!(along_axis, 5.0, 0.0)),
                geometry
                    .kind()
                    .includes(FaceIndex::new(0), &millimeter!(along_axis, 1000.0, 1000.0)),
            )
        };
        // The plane faces along z, so its points are given in the xy plane: x off the axis.
        let plane = |geometry: Geometry| {
            (
                geometry
                    .kind()
                    .includes(FaceIndex::new(0), &millimeter!(0.0, 5.0, 0.0)),
                geometry
                    .kind()
                    .includes(FaceIndex::new(0), &millimeter!(1000.0, 1000.0, 0.0)),
            )
        };
        assert_eq!(plane(Geometry::plane(None)), (true, true));
        assert_eq!(plane(Geometry::plane(Some(circle()?))), (true, false));
        let axis = Isometry::new(millimeter!(3.0, 0.0, 0.0), degree!(0.0, 90.0, 0.0))?;
        let extruded = Geometry::Extruded(Box::new(Extruded::new(
            axis,
            Face::new(SurfaceShape::Plane, Isometry::identity()),
            Face::new(
                SurfaceShape::Plane,
                Isometry::new_along_z(millimeter!(20.0))?,
            ),
            circle()?,
            Material::default(),
        )?));
        // Extruded along the node's x axis, the profile reaches around it in y and z; the front face
        // lies at x = 3 mm.
        assert_eq!(bounded(extruded, 3.0), (true, false));
        Ok(())
    }
    /// A hit tells where the ray meets the face, in the frame of the geometry and in that of the
    /// face, and whether a detector records it. Beyond the edge, or on a face that does not exist,
    /// there is none.
    #[test]
    fn a_ray_hits_a_face_where_the_face_reaches() -> OpmResult<()> {
        let frame = Isometry::new(millimeter!(1.0, -2.0, 30.0), degree!(10.0, 5.0, 0.0))?;
        let ray_at = |x: f64| {
            Ray::new(
                frame.transform_point(&millimeter!(x, -4.0, -20.0)),
                frame.transform_vector_f64(&Vector3::z()),
                nanometer!(1053.0),
                joule!(1.0),
            )
        };
        let mirror = moved_copy(&Geometry::plane(Some(circle()?)), &frame);
        let hit = mirror
            .intersect(SurfaceGeometry::FACE, &ray_at(3.0)?)
            .ok_or_else(|| OpossumError::Other("the ray missed the mirror".into()))?;
        for (found, wanted) in hit.local_point().iter().zip([3.0, -4.0, 0.0]) {
            assert_abs_diff_eq!(found.get::<millimeter>(), wanted, epsilon = 1e-9);
        }
        let point = frame.transform_point(&hit.local_point());
        assert_abs_diff_eq!(
            (point - hit.point()).map(|c| c.value).norm(),
            0.0,
            epsilon = 1e-15
        );
        let against = -frame.transform_vector_f64(&Vector3::z());
        assert_abs_diff_eq!((hit.normal() - against).norm(), 0.0, epsilon = 1e-12);
        assert!(hit.recorded());
        // The circle reaches 12.5 mm; at (12, -4) mm, 12.6 mm out, the ray misses the mirror.
        assert!(
            mirror
                .intersect(SurfaceGeometry::FACE, &ray_at(12.0)?)
                .is_none()
        );
        assert!(mirror.intersect(FaceIndex::new(1), &ray_at(3.0)?).is_none());
        // A detector is hit there too, but does not record it.
        let detector = moved_copy(
            &Geometry::detector(SurfaceShape::Plane, Some(circle()?))?,
            &frame,
        );
        let outside = detector
            .intersect(SurfaceGeometry::FACE, &ray_at(12.0)?)
            .ok_or_else(|| OpossumError::Other("the ray missed the detector".into()))?;
        assert!(!outside.recorded());
        Ok(())
    }
    /// A ray along z, the given distance off the axis in x and y.
    fn ray_along_z(x: f64, y: f64) -> OpmResult<Ray> {
        Ray::new_collimated(millimeter!(x, y, -10.0), nanometer!(1000.0), joule!(1.0))
    }
    /// The edge of a surface is measured across the axis of its rim, not across its tilted face:
    /// tilted by 30°, the plane is hit at y = 4.9 mm by a ray along the node's axis, a point
    /// 4.9 / cos 30° = 5.66 mm out in the plane's own frame, but within the 5 mm rim.
    #[test]
    fn the_rim_is_measured_across_its_axis() -> OpmResult<()> {
        let tilted = Isometry::new(millimeter!(0.0, 0.0, 0.0), degree!(30.0, 0.0, 0.0))?;
        let circle = Outline::new(CircleShape::new(millimeter!(5.0))?, None)?;
        let plane = Geometry::surface(
            Isometry::identity(),
            SurfaceShape::Plane,
            tilted,
            Some(circle),
        )?;
        assert!(
            plane
                .intersect(SurfaceGeometry::FACE, &ray_along_z(0.0, 4.9)?)
                .is_some()
        );
        assert!(
            plane
                .intersect(SurfaceGeometry::FACE, &ray_along_z(0.0, 5.1)?)
                .is_none()
        );
        Ok(())
    }
    /// A face ends where its component does, whatever kind of component that is: the front face of
    /// this wedge-shaped solid ends where the side face cuts it, which no outline states.
    #[test]
    fn a_face_of_a_parametric_solid_is_hit_up_to_the_other_faces() -> OpmResult<()> {
        let side = Isometry::new(millimeter!(5.0, 0.0, 5.0), degree!(0.0, 90.0, 0.0))?;
        let solid = Geometry::Parametric(Box::new(ParametricSolid::new(
            vec![
                (
                    Face::new(SurfaceShape::Plane, Isometry::identity()),
                    Side::Behind,
                ),
                (
                    Face::new(
                        SurfaceShape::Plane,
                        Isometry::new_along_z(millimeter!(10.0))?,
                    ),
                    Side::InFront,
                ),
                (Face::new(SurfaceShape::Plane, side), Side::InFront),
            ],
            Material::default(),
        )?));
        assert!(
            solid
                .intersect(FaceIndex::new(0), &ray_along_z(4.9, 0.0)?)
                .is_some()
        );
        assert!(
            solid
                .intersect(FaceIndex::new(0), &ray_along_z(5.1, 0.0)?)
                .is_none()
        );
        Ok(())
    }
    /// A sphere of 15 mm radius bounded to 12.5 mm around its axis is hit only on the sheet through
    /// its vertex: a ray tilted by 50° that reaches the sphere 135° from the vertex first, behind its
    /// equator and within the rim seen along the axis, misses it.
    #[test]
    fn a_hit_behind_the_equator_is_a_miss() -> OpmResult<()> {
        let sphere = Geometry::surface(
            Isometry::identity(),
            SurfaceShape::Sphere(Sphere::new(millimeter!(15.0))?),
            Isometry::identity(),
            Some(circle()?),
        )?;
        let (radius, polar, tilt) = (15.0, 135.0_f64.to_radians(), 50.0_f64.to_radians());
        let behind = (radius * polar.sin(), radius - radius * polar.cos());
        let direction = Vector3::new(-tilt.sin(), 0.0, tilt.cos());
        let steep = Ray::new(
            millimeter!(
                behind.0 - 30.0 * direction.x,
                0.0,
                behind.1 - 30.0 * direction.z
            ),
            direction,
            nanometer!(1000.0),
            joule!(1.0),
        )?;
        assert!(sphere.intersect(SurfaceGeometry::FACE, &steep).is_none());
        assert!(
            sphere
                .intersect(SurfaceGeometry::FACE, &ray_along_z(0.0, 5.0)?)
                .is_some()
        );
        Ok(())
    }
    /// A sphere of 1 m radius with its vertex at the origin, curving away towards +z, is hit at its
    /// vertex, with the normal against the ray; a ray running past it sideways misses it.
    #[test]
    fn a_ray_hits_a_sphere_at_its_vertex() -> OpmResult<()> {
        let sphere = Geometry::from(Face::new(
            SurfaceShape::Sphere(Sphere::new(meter!(1.0))?),
            Isometry::identity(),
        ));
        let towards = Ray::new_collimated(meter!(0.0, 0.0, -1.0), nanometer!(1000.0), joule!(1.0))?;
        let hit = sphere
            .intersect(SurfaceGeometry::FACE, &towards)
            .ok_or_else(|| OpossumError::Other("the ray missed the sphere".into()))?;
        assert!(
            hit.point().coords.map(|c| c.value).norm() < 1e-15,
            "{hit:?}"
        );
        assert!((hit.normal() + Vector3::z()).norm() < 1e-15, "{hit:?}");
        let past = Ray::new_collimated(meter!(2.0, 0.0, -1.0), nanometer!(1000.0), joule!(1.0))?;
        assert!(sphere.intersect(SurfaceGeometry::FACE, &past).is_none());
        Ok(())
    }
    /// A face on its own is an unbounded surface.
    #[test]
    fn a_face_on_its_own_is_an_unbounded_surface() -> OpmResult<()> {
        let face = Face::new(
            SurfaceShape::Plane,
            Isometry::new_along_z(millimeter!(5.0))?,
        );
        let geometry = Geometry::from(face.clone());
        assert_eq!(geometry.face(SurfaceGeometry::FACE), Some(&face));
        assert!(geometry.kind().window().is_none());
        assert!(
            geometry
                .kind()
                .includes(SurfaceGeometry::FACE, &millimeter!(1000.0, 1000.0, 5.0))
        );
        Ok(())
    }
    /// The given geometry with the given coating on its face 0.
    fn coated(mut geometry: Geometry, coating: CoatingType) -> OpmResult<Geometry> {
        geometry
            .surface_of_mut(FaceIndex::new(0))?
            .set_coating(coating);
        Ok(geometry)
    }
    /// A reflectivity of 20 %.
    fn twenty_percent() -> OpmResult<CoatingType> {
        Ok(CoatingConstantR::new(percent!(20.0))?.into())
    }
    /// Refract a bundle into vacuum at face 0 of the given component, with its ghost reflection
    /// and the light lost there.
    fn refract(geometry: &mut Geometry, rays: &mut Rays) -> OpmResult<(Rays, LostLight)> {
        geometry.interact_with_rays(
            FaceIndex::new(0),
            rays,
            &Refraction(Some(&refr_index_vaccuum())),
            ReflectedPart::Ghost,
            MissedSurfaceStrategy::Stop,
        )
    }
    /// Split a bundle at face 0 of the given component with a beam splitter of the given
    /// configuration, returning the reflected part and the light lost there.
    fn split(
        geometry: &mut Geometry,
        rays: &mut Rays,
        config: &SplittingConfig,
    ) -> OpmResult<(Rays, LostLight)> {
        geometry.interact_with_rays(
            FaceIndex::new(0),
            rays,
            config,
            ReflectedPart::Branch,
            MissedSurfaceStrategy::Stop,
        )
    }
    /// Both parts of a ray split at a surface keep its place in the ray tubes of its source,
    /// whichever part the node intends, and each takes its path on with what became of it.
    #[test]
    fn both_parts_of_a_split_ray_keep_its_source() -> OpmResult<()> {
        for part in [
            ReflectedPart::Ghost,
            ReflectedPart::Main,
            ReflectedPart::Branch,
        ] {
            let mut rays = Rays::new_uniform_collimated(
                nanometer!(1000.0),
                joule!(1.0),
                &Hexapolar::new(millimeter!(1.0), 1)?,
            )?
            .transformed_by_iso(&Isometry::new_along_z(millimeter!(-10.0))?);
            rays.attach_mesh()?;
            let sources_after = |outcome| {
                rays.iter()
                    .map(|ray| {
                        let mut source = ray.source().cloned();
                        if let Some(source) = &mut source {
                            source.record_surface_outcome(outcome);
                        }
                        source
                    })
                    .collect::<Vec<_>>()
            };
            let transmitted_sources = sources_after(SurfaceOutcome::Transmitted);
            let reflected_sources = sources_after(SurfaceOutcome::Reflected);
            let mut plane = coated(Geometry::plane(None), twenty_percent()?)?;
            let (reflected, _) = plane.interact_with_rays(
                FaceIndex::new(0),
                &mut rays,
                &Refraction(Some(&refr_index_vaccuum())),
                part,
                MissedSurfaceStrategy::Stop,
            )?;
            for (parts, sources) in [
                (&rays, transmitted_sources),
                (&reflected, reflected_sources),
            ] {
                let kept = parts
                    .iter()
                    .map(|ray| ray.source().cloned())
                    .collect::<Vec<_>>();
                assert_eq!(kept, sources, "{part:?}");
            }
        }
        Ok(())
    }
    /// A bundle without a valid ray passes a surface untouched and without a warning: the node
    /// where its light was lost warned already.
    #[test]
    fn refraction_of_a_bundle_without_valid_rays() -> OpmResult<()> {
        let mut stopped = collimated_ray_along_z(nanometer!(1000.0))?;
        stopped.set_invalid();
        for mut rays in [Rays::default(), Rays::from(stopped)] {
            let arriving = rays.clone();
            testing_logger::setup();
            let (reflected, lost) = refract(&mut Geometry::plane(None), &mut rays)?;
            check_logs(log::Level::Warn, vec![]);
            assert_eq!(rays, arriving);
            assert_eq!(reflected.nr_of_rays(false), 0);
            assert_eq!(lost, LostLight::default());
        }
        Ok(())
    }
    /// An unbounded plane at the given z on the axis, tilted by the given angle about the x axis.
    fn plane_tilted_about_x(z: f64, angle: f64) -> OpmResult<Geometry> {
        let frame = Isometry::new(millimeter!(0.0, 0.0, z), degree!(angle, 0.0, 0.0))?;
        Ok(Geometry::from(Face::new(SurfaceShape::Plane, frame)))
    }
    /// A surface records the fluence that lies on itself: met at 60°, the beam spreads over twice
    /// the area, so the surface sees half the fluence.
    #[test]
    fn a_surface_records_the_fluence_on_itself() -> OpmResult<()> {
        let middle_at = |angle: f64| -> OpmResult<f64> {
            let mut plane = plane_tilted_about_x(10.0, angle)?;
            let mut rays = crate::utils::test_helper::helper::hexapolar_bundle(5)?;
            rays.attach_mesh()?;
            plane.interact_with_rays(
                SurfaceGeometry::FACE,
                &mut rays,
                &Refraction(None),
                ReflectedPart::Ghost,
                MissedSurfaceStrategy::Stop,
            )?;
            let map = plane
                .surface_of_mut(SurfaceGeometry::FACE)?
                .get_rays_hit_map(0, rays.uuid())
                .ok_or_else(|| OpossumError::Other("the surface recorded no hit".into()))?
                .calc_fluence_map((101, 101), &FluenceEstimator::Voronoi, None, None)?;
            crate::utils::test_helper::helper::fluence_near(&map, 0.0, 0.0)
        };
        approx::assert_relative_eq!(middle_at(60.0)?, middle_at(0.0)? / 2.0, max_relative = 1e-9);
        Ok(())
    }
    /// The intended beam of a reflection continues the incoming bundle.
    #[test]
    fn a_main_reflection_continues_the_bundle() -> OpmResult<()> {
        let mut rays = Rays::default();
        let node_uuid = Uuid::new_v4();
        let parent_uuid = Uuid::new_v4();
        rays.set_node_origin_uuid(node_uuid);
        rays.set_parent_uuid(parent_uuid);
        rays.set_parent_node_split_idx(10);
        let (reflected, _) = Geometry::plane(None).interact_with_rays(
            SurfaceGeometry::FACE,
            &mut rays,
            &Refraction(Some(&refr_index_vaccuum())),
            ReflectedPart::Main,
            MissedSurfaceStrategy::Stop,
        )?;
        assert_eq!(*reflected.parent_pos_split_idx(), 10);
        assert_eq!(reflected.node_origin(), &Some(node_uuid));
        assert_eq!(reflected.parent_id(), Some(parent_uuid));
        assert_eq!(reflected.uuid(), rays.uuid());
        Ok(())
    }
    /// A ghost reflection branches off the incoming bundle where the rays hit the surface: it is a
    /// bounce of its own and starts its position history there.
    #[test]
    fn a_ghost_reflection_branches_off_the_bundle() -> OpmResult<()> {
        let mut rays = Rays::from(collimated_ray_along_z(nanometer!(1000.0))?);
        let (reflected, _) = refract(
            &mut coated(Geometry::plane(None), twenty_percent()?)?,
            &mut rays,
        )?;
        assert_eq!(reflected.parent_id(), Some(rays.uuid()));
        assert_eq!(*reflected.parent_pos_split_idx(), rays.ray_history_len());
        assert_eq!(reflected.bounce_lvl(), rays.bounce_lvl() + 1);
        assert_eq!(reflected.ray_history_len(), 0);
        Ok(())
    }
    #[test]
    fn an_unknown_face_is_an_error() -> OpmResult<()> {
        let mut rays = Rays::from(collimated_ray_along_z(nanometer!(1000.0))?);
        let error = Geometry::plane(None)
            .interact_with_rays(
                FaceIndex::new(1),
                &mut rays,
                &Refraction(None),
                ReflectedPart::Ghost,
                MissedSurfaceStrategy::Stop,
            )
            .expect_err("a face that does not exist was traced");
        assert!(error.to_string().contains("there is no face 1"), "{error}");
        Ok(())
    }
    /// A passive surface keeps the refractive index of each ray, and so its direction.
    #[test]
    fn a_passive_refraction_keeps_the_direction() -> OpmResult<()> {
        let mut rays = Rays::default();
        let mut ray0 = Ray::new(
            millimeter!(0., 0., -10.),
            vector![0.0, 1.0, 1.0],
            nanometer!(1053.0),
            joule!(1.0),
        )?;
        ray0.set_refractive_index(&RefrIndexConst::new(1.5)?.into())?;
        let mut ray1 = Ray::new(
            millimeter!(0., 1., -10.),
            vector![0.0, 1.0, 1.0],
            nanometer!(1053.0),
            joule!(1.0),
        )?;
        ray1.set_refractive_index(&RefrIndexConst::new(2.0)?.into())?;
        rays.add_ray(ray0);
        rays.add_ray(ray1);
        Geometry::plane(None).interact_with_rays(
            SurfaceGeometry::FACE,
            &mut rays,
            &Refraction(None),
            ReflectedPart::Ghost,
            MissedSurfaceStrategy::Stop,
        )?;
        for ray in rays.iter() {
            assert_abs_diff_eq!(ray.direction(), vector![0.0, 1.0, 1.0].normalize());
        }
        Ok(())
    }
    /// A ray starting behind a plane misses it and is lost there with its energy. The geometry
    /// does not warn: it does not know the node, which does.
    #[test]
    fn refraction_missed() -> OpmResult<()> {
        let mut rays = Rays::from(Ray::new_collimated(
            millimeter!(0.0, 0.0, 1.0),
            nanometer!(1000.0),
            joule!(1.0),
        )?);
        testing_logger::setup();
        let (reflected, lost) = refract(&mut Geometry::plane(None), &mut rays)?;
        check_logs(log::Level::Warn, vec![]);
        assert_eq!(reflected.nr_of_rays(false), 0);
        assert_lost(&lost, 1, &[(LossCause::Missed, 1)])
    }
    /// Assert how many rays of the beam arrived at a surface, and how many were lost there for
    /// each cause. Every ray carries 1 J.
    fn assert_lost(
        lost: &LostLight,
        arrived: usize,
        causes: &[(LossCause, usize)],
    ) -> OpmResult<()> {
        let ray = collimated_ray_along_z(nanometer!(1000.0))?;
        let one_joule_each = |rays: usize| {
            let mut amount = LightAmount::default();
            for _ in 0..rays {
                amount += LightAmount::in_beam(&ray);
            }
            amount
        };
        assert_eq!(lost.arrived(), one_joule_each(arrived), "arrived");
        let expected = causes
            .iter()
            .map(|&(cause, rays)| (cause, one_joule_each(rays)))
            .collect::<Vec<_>>();
        assert_eq!(lost.lost().collect::<Vec<_>>(), expected, "lost");
        Ok(())
    }
    /// Of a ray hitting a bounded plane and one passing beside it, one arrived and was lost.
    #[test]
    fn a_ray_beside_a_component_is_lost_and_one_on_it_is_not() -> OpmResult<()> {
        let along_z = |y: f64| {
            Ray::new_collimated(millimeter!(0.0, y, -10.0), nanometer!(1000.0), joule!(1.0))
        };
        let mut rays = Rays::from(vec![along_z(1.0)?, along_z(10.0)?]);
        let (_, lost) = refract(&mut bounded_plane()?, &mut rays)?;
        assert_lost(&lost, 2, &[(LossCause::Missed, 1)])
    }
    /// A ghost that misses a component is not counted, neither as arrived nor as lost: only the
    /// light of the beam is.
    #[test]
    fn a_ghost_missing_a_component_is_not_counted() -> OpmResult<()> {
        let mut rays = Rays::from(collimated_ray_along_z(nanometer!(1000.0))?);
        let (mut ghosts, _) = refract(
            &mut coated(plane_tilted_about_x(0.0, 0.0)?, twenty_percent()?)?,
            &mut rays,
        )?;
        assert_eq!(
            ghosts
                .iter()
                .map(Ray::number_of_bounces)
                .collect::<Vec<_>>(),
            [1]
        );
        // The ghost runs back along -z, away from a plane further down the axis.
        let (_, lost) = refract(&mut plane_tilted_about_x(10.0, 0.0)?, &mut ghosts)?;
        assert_eq!(lost, LostLight::default());
        Ok(())
    }
    /// A ray that would leave glass at a steep angle is totally reflected: it goes on, turned
    /// back, and is lost to the beam.
    #[test]
    fn a_totally_reflected_ray_is_lost_to_the_beam() -> OpmResult<()> {
        let mut inside_glass = Ray::new(
            millimeter!(0.0, 0.0, -10.0),
            vector![0.0, 1.0, 1.0],
            nanometer!(1000.0),
            joule!(1.0),
        )?;
        inside_glass.set_refractive_index(&RefrIndexConst::new(1.5)?.into())?;
        let mut rays = Rays::from(inside_glass);
        let (_, lost) = refract(&mut Geometry::plane(None), &mut rays)?;
        assert!(rays.iter().all(Ray::valid), "it goes on");
        assert_lost(&lost, 1, &[(LossCause::TotallyReflected, 1)])
    }
    /// The light lost at a surface is added up over every bundle the analysis sends there.
    #[test]
    fn propagating_adds_up_the_light_lost_in_every_bundle() -> OpmResult<()> {
        let mut geometry = Geometry::plane(None);
        let behind = |rays: usize| -> OpmResult<Rays> {
            let ray =
                Ray::new_collimated(millimeter!(0.0, 0.0, 1.0), nanometer!(1000.0), joule!(1.0))?;
            Ok(Rays::from(vec![ray; rays]))
        };
        let mut bundles = vec![behind(1)?, behind(2)?];
        let lost = propagate(
            &mut geometry,
            SurfaceGeometry::FACE,
            &mut bundles,
            &RayTraceConfig::default(),
        )?;
        assert_lost(&lost, 3, &[(LossCause::Missed, 3)])
    }
    /// A coating that reflects everything leaves the transmitted ray without energy. A ray trace
    /// drops it below its minimum energy per ray, and that light counts as lost at the surface.
    #[test]
    fn a_ray_trace_reports_the_light_it_drops_below_its_threshold() -> OpmResult<()> {
        let all_reflected = CoatingConstantR::new(percent!(100.0))?.into();
        let mut mirror = coated(Geometry::plane(None), all_reflected)?;
        let mut bundles = vec![Rays::from(collimated_ray_along_z(nanometer!(1000.0))?)];
        let lost = propagate(
            &mut mirror,
            SurfaceGeometry::FACE,
            &mut bundles,
            &RayTraceConfig::default(),
        )?;
        let found = lost
            .lost()
            .map(|(cause, amount)| (cause, amount.rays(), amount.energy()))
            .collect::<Vec<_>>();
        assert_eq!(found, [(LossCause::BelowThreshold, 1, joule!(0.0))]);
        Ok(())
    }
    #[test]
    fn refraction_energy() -> OpmResult<()> {
        let mut rays = Rays::default();
        rays.add_ray(Ray::new_collimated(
            millimeter!(0.0, 0.0, -1.0),
            nanometer!(1000.0),
            joule!(1.0),
        )?);
        let (reflected, _) = refract(
            &mut coated(Geometry::plane(None), twenty_percent()?)?,
            &mut rays,
        )?;
        assert_eq!(rays.total_energy(), joule!(0.8));
        assert_eq!(reflected.total_energy(), joule!(0.2));
        Ok(())
    }
    /// A flat surface through the origin, tilted by 45° about the y axis.
    fn tilted_splitting_plane() -> OpmResult<Geometry> {
        let iso = Isometry::new(millimeter!(0., 0., 0.), degree!(0., 45., 0.))?;
        Ok(Geometry::from(Face::new(SurfaceShape::Plane, iso)))
    }
    fn collimated_ray_along_z(wavelength: Length) -> OpmResult<Ray> {
        Ray::new_collimated(millimeter!(0., 0., -10.), wavelength, joule!(1.0))
    }
    fn energies(rays: &Rays) -> Vec<Energy> {
        rays.iter().map(Ray::energy).collect()
    }
    #[test]
    fn splitting_tilted() -> OpmResult<()> {
        let mut rays = Rays::from(collimated_ray_along_z(nanometer!(1000.0))?);
        let mut plane = tilted_splitting_plane()?;
        let (reflected, _) = split(
            &mut plane,
            &mut rays,
            &SplittingConfig::Ratio(percent!(60.0)),
        )?;
        assert_abs_diff_eq!(rays.total_energy().get::<joule>(), 0.6);
        assert_abs_diff_eq!(reflected.total_energy().get::<joule>(), 0.4);
        let transmitted_ray = rays.iter().next().expect("a transmitted ray");
        let reflected_ray = reflected.iter().next().expect("a reflected ray");
        assert_abs_diff_eq!(transmitted_ray.direction(), Vector3::z(), epsilon = 1e-12);
        assert_abs_diff_eq!(reflected_ray.direction().x.abs(), 1.0, epsilon = 1e-12);
        assert_abs_diff_eq!(reflected_ray.direction().y, 0.0, epsilon = 1e-12);
        assert_abs_diff_eq!(reflected_ray.direction().z, 0.0, epsilon = 1e-12);
        assert_eq!(reflected_ray.position(), transmitted_ray.position());
        Ok(())
    }
    #[test]
    fn splitting_ignores_the_surface_coating() -> OpmResult<()> {
        let mut rays = Rays::from(collimated_ray_along_z(nanometer!(1000.0))?);
        let mut plane = coated(tilted_splitting_plane()?, twenty_percent()?)?;
        let (reflected, _) = split(
            &mut plane,
            &mut rays,
            &SplittingConfig::Ratio(percent!(60.0)),
        )?;
        assert_abs_diff_eq!(rays.total_energy().get::<joule>(), 0.6);
        assert_abs_diff_eq!(reflected.total_energy().get::<joule>(), 0.4);
        Ok(())
    }
    #[test]
    fn splitting_keeps_both_parts_intended() -> OpmResult<()> {
        let mut rays = Rays::from(collimated_ray_along_z(nanometer!(1000.0))?);
        let mut plane = tilted_splitting_plane()?;
        let (reflected, _) = split(
            &mut plane,
            &mut rays,
            &SplittingConfig::Ratio(percent!(60.0)),
        )?;
        // the reflected part is an intended beam, not a ghost reflection
        assert_eq!(reflected.bounce_lvl(), rays.bounce_lvl());
        // neither part loses the position history before the splitting surface
        assert_eq!(rays.ray_history_len(), 1);
        assert_eq!(reflected.ray_history_len(), 1);
        assert_ne!(reflected.uuid(), rays.uuid());
        assert!(reflected.parent_id().is_none());
        Ok(())
    }
    /// The second beam of a beam splitter is a bundle of its own that came from where the
    /// incoming one came from: the reflection is intended, so origin and parent stay.
    #[test]
    fn a_second_beam_keeps_where_the_bundle_came_from() -> OpmResult<()> {
        let mut rays = Rays::from(collimated_ray_along_z(nanometer!(1000.0))?);
        let (node_uuid, parent_uuid) = (Uuid::new_v4(), Uuid::new_v4());
        rays.set_node_origin_uuid(node_uuid);
        rays.set_parent_uuid(parent_uuid);
        rays.set_parent_node_split_idx(10);
        let mut plane = tilted_splitting_plane()?;
        let (reflected, _) = split(
            &mut plane,
            &mut rays,
            &SplittingConfig::Ratio(percent!(60.0)),
        )?;
        assert_eq!(reflected.node_origin(), &Some(node_uuid));
        assert_eq!(reflected.parent_id(), Some(parent_uuid));
        assert_eq!(*reflected.parent_pos_split_idx(), 10);
        assert_ne!(reflected.uuid(), rays.uuid());
        Ok(())
    }
    /// A short pass transmitting below 1000 nm, defined from 500 nm to 1500 nm.
    fn short_pass() -> OpmResult<EdgeFilter> {
        EdgeFilter::new(
            EdgeFilterType::ShortPass,
            nanometer!(1000.0),
            percent!(0.0)..percent!(100.0),
            None,
            nanometer!(500.0)..nanometer!(1500.0),
            nanometer!(1.0),
        )
    }
    #[test]
    fn splitting_by_spectrum() -> OpmResult<()> {
        let config = SplittingConfig::Spectrum(short_pass()?.into());
        let mut rays = Rays::default();
        rays.add_ray(collimated_ray_along_z(nanometer!(999.0))?);
        rays.add_ray(collimated_ray_along_z(nanometer!(1001.0))?);
        let mut plane = tilted_splitting_plane()?;
        let (reflected, _) = split(&mut plane, &mut rays, &config)?;
        assert_eq!(energies(&rays), [joule!(1.0), joule!(0.0)]);
        assert_eq!(energies(&reflected), [joule!(0.0), joule!(1.0)]);

        let mut rays = Rays::from(collimated_ray_along_z(nanometer!(1501.0))?);
        assert!(split(&mut plane, &mut rays, &config).is_err());
        Ok(())
    }
    /// Split a bundle at face 0 of the given component by the coating of its surface, keeping
    /// both parts.
    fn split_by_coating(geometry: &mut Geometry, rays: &mut Rays) -> OpmResult<Rays> {
        let (reflected, _) = geometry.interact_with_rays(
            FaceIndex::new(0),
            rays,
            &Refraction(None),
            ReflectedPart::Branch,
            MissedSurfaceStrategy::Stop,
        )?;
        Ok(reflected)
    }
    #[test]
    fn a_separator_coating_splits_like_its_configuration() -> OpmResult<()> {
        let mut rays = Rays::from(collimated_ray_along_z(nanometer!(1000.0))?);
        let separator = SplittingConfigBuilder::FixedRatio(percent!(60.0)).into();
        let mut plane = coated(tilted_splitting_plane()?, separator)?;
        let reflected = split_by_coating(&mut plane, &mut rays)?;
        assert_abs_diff_eq!(rays.total_energy().get::<joule>(), 0.6);
        assert_abs_diff_eq!(reflected.total_energy().get::<joule>(), 0.4);
        Ok(())
    }
    #[test]
    fn a_separator_coating_splits_by_spectrum() -> OpmResult<()> {
        let separator =
            SplittingConfigBuilder::Spectrum(SpectralFilterBuilder::EdgeFilter(short_pass()?));
        let mut plane = coated(tilted_splitting_plane()?, separator.into())?;
        let mut rays = Rays::default();
        rays.add_ray(collimated_ray_along_z(nanometer!(999.0))?);
        rays.add_ray(collimated_ray_along_z(nanometer!(1001.0))?);
        let reflected = split_by_coating(&mut plane, &mut rays)?;
        assert_eq!(energies(&rays), [joule!(1.0), joule!(0.0)]);
        assert_eq!(energies(&reflected), [joule!(0.0), joule!(1.0)]);

        let mut rays = Rays::from(collimated_ray_along_z(nanometer!(1501.0))?);
        assert!(split_by_coating(&mut plane, &mut rays).is_err());
        Ok(())
    }
    #[test]
    fn splitting_missed() -> OpmResult<()> {
        let mut rays = Rays::from(Ray::new_collimated(
            millimeter!(0.0, 0.0, 1.0),
            nanometer!(1000.0),
            joule!(1.0),
        )?);
        testing_logger::setup();
        let (reflected, lost) = split(
            &mut Geometry::plane(None),
            &mut rays,
            &SplittingConfig::Ratio(percent!(60.0)),
        )?;
        check_logs(log::Level::Warn, vec![]);
        assert_eq!(reflected.nr_of_rays(false), 0);
        assert_lost(&lost, 1, &[(LossCause::Missed, 1)])
    }
    /// A plane through the node, its component reaching 5 mm around the node's axis.
    fn bounded_plane() -> OpmResult<Geometry> {
        Ok(Geometry::plane(Some(Outline::new(
            CircleShape::new(millimeter!(5.0))?,
            None,
        )?)))
    }
    /// A ray along z, the given distance off the axis in y.
    fn ray_at(y: f64) -> OpmResult<Ray> {
        Ray::new_collimated(millimeter!(0.0, y, -10.0), nanometer!(1000.0), joule!(1.0))
    }
    /// A plane through the node, its component a ring: 5 mm around the node's axis with a bore of
    /// 2 mm around it.
    fn ring_plane() -> OpmResult<Geometry> {
        Ok(Geometry::plane(Some(Outline::new(
            CircleShape::new(millimeter!(5.0))?,
            Some(Bore::new(
                CircleShape::new(millimeter!(2.0))?,
                millimeter!(0.0, 0.0),
                degree!(0.0),
            )),
        )?)))
    }
    /// A bore lies within the face: a ray through it meets the face, but no material, so the hit
    /// is not recorded. A ray beside the edge meets nothing.
    #[test]
    fn a_ray_through_a_bore_meets_the_face_but_no_material() -> OpmResult<()> {
        let ring = ring_plane()?;
        for (y, material) in [(0.0, Some(false)), (3.0, Some(true)), (6.0, None)] {
            let hit = ring.intersect(SurfaceGeometry::FACE, &ray_at(y)?);
            assert_eq!(hit.map(|hit| hit.on_material()), material, "at {y} mm");
            assert_eq!(hit.map(|hit| hit.recorded()), material, "at {y} mm");
        }
        Ok(())
    }
    /// Light through a bore passes the surface untouched, even where the strategy stops rays that
    /// miss it: it keeps its way, sends nothing back and leaves no hit. The coating acts on the
    /// material only.
    #[test]
    fn light_through_a_bore_passes_untouched() -> OpmResult<()> {
        let mut ring = coated(
            ring_plane()?,
            CoatingConstantR::new(percent!(100.0))?.into(),
        )?;
        let mut rays = Rays::from(vec![ray_at(0.0)?, ray_at(3.0)?]);
        let reflected = split_by_coating(&mut ring, &mut rays)?;
        assert_eq!(energies(&rays), [joule!(1.0), joule!(0.0)]);
        assert_eq!(energies(&reflected), [joule!(1.0)]);
        let through = rays
            .iter()
            .next()
            .ok_or_else(|| OpossumError::Other("the bundle lost its ray".into()))?;
        assert!(through.valid());
        assert_eq!(through.position(), millimeter!(0.0, 0.0, -10.0));
        assert_eq!(through.direction(), Vector3::z());
        let hits = ring
            .surface_of_mut(SurfaceGeometry::FACE)?
            .get_rays_hit_map(0, rays.uuid())
            .map(|hit_map| hit_map.hit_points().len());
        assert_eq!(hits, Some(1), "only the ray on the material leaves a hit");
        Ok(())
    }
    /// A surface that acts on some rays and lets others pass parts their paths: the rays on the
    /// material take one path, those through the bore and beside the edge, which the surface lets
    /// pass, another. The parts the surface reflects take a third.
    #[test]
    fn a_surface_acting_on_some_rays_only_parts_their_paths() -> OpmResult<()> {
        let mut ring = coated(ring_plane()?, CoatingConstantR::new(percent!(50.0))?.into())?;
        let off_the_line = Ray::new_collimated(
            millimeter!(3.0, 3.0, -10.0),
            nanometer!(1000.0),
            joule!(1.0),
        )?;
        let mut rays = Rays::from(vec![ray_at(0.0)?, ray_at(3.0)?, ray_at(6.0)?, off_the_line]);
        rays.attach_mesh()?;
        let (reflected, _) = ring.interact_with_rays(
            FaceIndex::new(0),
            &mut rays,
            &Refraction(None),
            ReflectedPart::Branch,
            MissedSurfaceStrategy::Ignore,
        )?;
        let path = |ray: &Ray| ray.source().map(crate::light::RaySource::path);
        let paths = rays.iter().map(path).collect::<Vec<_>>();
        let (bore, material) = (paths[0], paths[1]);
        assert!(bore.is_some() && material.is_some(), "{paths:?}");
        assert_ne!(material, bore);
        assert_eq!(paths, [bore, material, bore, material]);
        let reflected = reflected.iter().map(path).collect::<Vec<_>>();
        assert_eq!(reflected, [reflected[0]; 2]);
        assert!(!paths.contains(&reflected[0]), "{reflected:?}");
        Ok(())
    }
    /// Total reflection counts as a reflection, though the surface splits nothing off. Leaving glass
    /// of n = 1.5 a ray is totally reflected beyond 41.8° to the surface normal: at 45° it is, at
    /// 35° it is not. Both the place in the ray tubes and that among the samples of the source
    /// record it.
    #[test]
    fn a_totally_reflected_ray_takes_the_path_of_a_reflection() -> OpmResult<()> {
        let glass = RefractiveIndexType::from(RefrIndexConst::new(1.5)?);
        let at_angle = |degrees: f64| -> OpmResult<Ray> {
            let (sin, cos) = degrees.to_radians().sin_cos();
            let mut ray = Ray::new(
                millimeter!(0.0, 0.0, -10.0),
                vector![0.0, sin, cos],
                nanometer!(1000.0),
                joule!(1.0),
            )?;
            ray.set_refractive_index(&glass)?;
            let sample = SourceSample::new(Uuid::nil(), 0, 0)?;
            ray.set_start(Time::zero(), Length::zero(), sample);
            Ok(ray)
        };
        let mut rays = Rays::from(vec![at_angle(45.0)?, at_angle(35.0)?]);
        rays.attach_mesh()?;
        refract(&mut Geometry::plane(None), &mut rays)?;
        let mut expected = [LightPath::default(); 2];
        expected[0].record_surface_outcome(SurfaceOutcome::Reflected);
        expected[1].record_surface_outcome(SurfaceOutcome::Transmitted);
        for (ray, expected) in rays.iter().zip(expected) {
            assert_eq!(ray.source().map(RaySource::path), Some(expected));
            assert_eq!(ray.source_sample().map(|tag| tag.path), Some(expected));
        }
        Ok(())
    }
    /// Light through the bore of a body passes both faces unbent, even where the strategy stops
    /// rays that miss them; light on the material is refracted into the glass.
    #[test]
    fn light_through_the_bore_of_a_body_passes_unbent() -> OpmResult<()> {
        let mut plate = Geometry::singlet(
            millimeter!(f64::INFINITY),
            millimeter!(f64::INFINITY),
            millimeter!(10.0),
            Outline::new(
                CircleShape::new(millimeter!(5.0))?,
                Some(Bore::new(
                    CircleShape::new(millimeter!(2.0))?,
                    millimeter!(0.0, 0.0),
                    degree!(0.0),
                )),
            )?,
            Material::from(&RefrIndexConst::new(1.5)?),
        )?;
        let slanted = vector![0.0, 0.05, 1.0].normalize();
        let ray_from = |y: f64| {
            Ray::new(
                millimeter!(0.0, y, -10.0),
                slanted,
                nanometer!(1000.0),
                joule!(1.0),
            )
        };
        let mut rays = Rays::from(vec![ray_from(0.0)?, ray_from(3.0)?]);
        let glass = RefractiveIndexType::from(RefrIndexConst::new(1.5)?);
        for (face, index) in [
            (Extruded::FRONT, &glass),
            (Extruded::REAR, &refr_index_vaccuum()),
        ] {
            plate.interact_with_rays(
                face,
                &mut rays,
                &Refraction(Some(index)),
                ReflectedPart::Ghost,
                MissedSurfaceStrategy::Stop,
            )?;
        }
        let mut rays = rays.iter();
        let (through, beside) = (
            rays.next()
                .ok_or_else(|| OpossumError::Other("no ray".into()))?,
            rays.next()
                .ok_or_else(|| OpossumError::Other("no ray".into()))?,
        );
        assert!(through.valid());
        assert_eq!(through.position(), millimeter!(0.0, 0.0, -10.0));
        assert_abs_diff_eq!(through.direction(), slanted, epsilon = 1e-12);
        assert!(beside.valid());
        assert_abs_diff_eq!(beside.position().z.value, 0.01, epsilon = 1e-12);
        assert!(
            beside.position().y.value > 0.0035,
            "refracted towards the axis"
        );
        Ok(())
    }
    /// A bore tilted by 45° towards −x runs through a 6 mm plate along its own axis: a ray along that
    /// axis meets both faces in the bore, while one along the axis of the plate meets the front
    /// face in the bore and the rear face on the material, 6 mm beside where the bore comes out.
    #[test]
    fn a_tilted_bore_runs_through_a_plate_along_its_own_axis() -> OpmResult<()> {
        let plate = Geometry::singlet(
            millimeter!(f64::INFINITY),
            millimeter!(f64::INFINITY),
            millimeter!(6.0),
            Outline::new(
                CircleShape::new(millimeter!(12.5))?,
                Some(
                    Bore::new(
                        CircleShape::new(millimeter!(1.0))?,
                        millimeter!(0.0, 0.0),
                        degree!(0.0),
                    )
                    .with_tilt(degree!(0.0), degree!(-45.0)),
                ),
            )?,
            Material::from(&RefrIndexConst::new(1.5)?),
        )?;
        let along = vector![-1.0, 0.0, 1.0].normalize();
        let along_the_bore = Ray::new(
            millimeter!(10.0, 0.0, -10.0),
            along,
            nanometer!(1000.0),
            joule!(1.0),
        )?;
        let along_the_plate = ray_at(0.0)?;
        let on_material = |face, ray: &Ray| {
            plate
                .intersect(face, ray)
                .map(|hit| (hit.point(), hit.on_material()))
        };
        assert_eq!(
            on_material(Extruded::FRONT, &along_the_bore),
            Some((millimeter!(0.0, 0.0, 0.0), false))
        );
        let rear = on_material(Extruded::REAR, &along_the_bore)
            .ok_or_else(|| OpossumError::Other("the ray missed the rear face".into()))?;
        assert_abs_diff_eq!(rear.0.x.value, -0.006, epsilon = 1e-12);
        assert!(!rear.1, "the ray along the bore leaves through it");
        assert_eq!(
            on_material(Extruded::FRONT, &along_the_plate).map(|(_, material)| material),
            Some(false)
        );
        assert_eq!(
            on_material(Extruded::REAR, &along_the_plate).map(|(_, material)| material),
            Some(true)
        );
        Ok(())
    }
    /// The neutral split that places the optical axis brings its own coating, so the axis sees
    /// the edge only: in the bore it is split as on the material.
    #[test]
    fn the_axis_is_split_in_a_bore_as_on_the_material() -> OpmResult<()> {
        let mut rays = Rays::from(ray_at(0.0)?);
        let (reflected, _) = split(
            &mut ring_plane()?,
            &mut rays,
            &SplittingConfig::Ratio(percent!(50.0)),
        )?;
        assert_eq!(energies(&rays), [joule!(0.5)]);
        assert_eq!(energies(&reflected), [joule!(0.5)]);
        Ok(())
    }
    /// Propagate bundles through the passive surface of a face of a component, returning the
    /// light lost there.
    fn propagate(
        geometry: &mut Geometry,
        face: FaceIndex,
        bundles: &mut Vec<Rays>,
        strategy: &dyn PropagationStrategy,
    ) -> OpmResult<LostLight> {
        geometry.propagate_rays(
            face,
            bundles,
            &Refraction(None),
            ReflectedPart::Ghost,
            Uuid::new_v4(),
            strategy,
        )
    }
    /// In a ghost focus analysis, the ghost a surface reflects in one pass joins the bundles there
    /// in the next pass of the same way, once; a pass through a reference to the node is another
    /// way and leaves it waiting.
    #[test]
    fn a_ghost_joins_the_next_pass_of_the_same_way_once() -> OpmResult<()> {
        let mut plane = coated(bounded_plane()?, twenty_percent()?)?;
        let node_itself = GhostFocusConfig::default();
        let through_a_reference = node_itself.through_reference(Uuid::new_v4());
        // the bundles leaving a pass, and the ghost the pass reflected
        let mut pass = |config: &GhostFocusConfig| -> OpmResult<(Vec<Rays>, Uuid)> {
            let mut bundles = vec![Rays::from(ray_at(0.0)?)];
            let arriving = bundles[0].uuid();
            propagate(&mut plane, SurfaceGeometry::FACE, &mut bundles, config)?;
            Ok((bundles, arriving))
        };
        let (leaving, first) = pass(&node_itself)?;
        assert_eq!(leaving.len(), 1, "no ghost waits yet");
        let (leaving, _) = pass(&through_a_reference)?;
        assert_eq!(leaving.len(), 1, "the ghost waits for its own way");
        let (leaving, second) = pass(&node_itself)?;
        assert_eq!(leaving.len(), 2, "the ghost of the first pass joins");
        assert_eq!(leaving[1].parent_id(), Some(first));
        let (leaving, _) = pass(&node_itself)?;
        assert_eq!(leaving.len(), 2, "only the ghost of the last pass joins");
        assert_eq!(leaving[1].parent_id(), Some(second));
        Ok(())
    }
    /// A ray trace invalidates the rays the surface pass leaves below its energy threshold. The
    /// positioning run keeps them: geometry alone places the optical axis.
    #[test]
    fn a_ray_trace_drops_rays_below_the_energy_threshold() -> OpmResult<()> {
        let mut config = RayTraceConfig::default();
        config.set_min_energy_per_ray(joule!(0.5))?;
        for (config, valid) in [(config.for_positioning(), 2), (config, 1)] {
            let weak = Ray::new_collimated(
                millimeter!(0.0, 0.0, -10.0),
                nanometer!(1000.0),
                joule!(0.1),
            )?;
            let mut bundles = vec![Rays::from(vec![ray_at(0.0)?, weak])];
            propagate(
                &mut bounded_plane()?,
                SurfaceGeometry::FACE,
                &mut bundles,
                &config,
            )?;
            assert_eq!(bundles[0].nr_of_rays(true), valid);
        }
        Ok(())
    }
    /// A bundle is traced at the face it is given: the rear face of a plate here, so a ray along
    /// the axis meets it 10 mm behind the front.
    #[test]
    fn a_bundle_is_traced_at_the_face_it_is_given() -> OpmResult<()> {
        let mut plate = Geometry::singlet(
            millimeter!(f64::INFINITY),
            millimeter!(f64::INFINITY),
            millimeter!(10.0),
            Outline::new(CircleShape::new(millimeter!(5.0))?, None)?,
            Material::default(),
        )?;
        let mut bundles = vec![Rays::from(ray_at(0.0)?)];
        propagate(
            &mut plate,
            Extruded::REAR,
            &mut bundles,
            &RayTraceConfig::default(),
        )?;
        let ray = bundles[0]
            .iter()
            .next()
            .ok_or_else(|| OpossumError::Other("the bundle lost its ray".into()))?;
        assert_eq!(ray.position(), millimeter!(0.0, 0.0, 10.0));
        Ok(())
    }
}
