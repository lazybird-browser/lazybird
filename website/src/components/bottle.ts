import * as THREE from 'three';
import { mergeVertices } from 'three/examples/jsm/utils/BufferGeometryUtils.js';

const LIQUID_COLOR = new THREE.Color(0xc8101e);
const FOAM_COLOR = new THREE.Color(0xff5a48);
const WATER_COLOR = new THREE.Color(0x6fb6ea);
const WATER_FOAM_COLOR = new THREE.Color(0xffffff);
/** In the bottle's own units: the base of the neck, where the bulb's liquid reaches upright. */
const NECK_BOTTOM = -1.2;
/** In the bottle's own units: as high up the neck as the climbing liquid goes, past halfway. */
const NECK_TOP = 1.1;
/** How far the liquid sits inside the glass, in the bottle's own units. */
const GLASS_THICKNESS = 0.05;
/** World units below the surface where the lighter foam band starts. */
const FOAM_DEPTH = 0.08;

const SLOSH_STIFFNESS = 60;
const SLOSH_DAMPING = 3.5;
/** How strongly a change in the bottle's spin tips the surface. */
const SLOSH_INERTIA = 0.25;
const MAX_SLOSH = 0.35;

/** The rings' height at the start, in world units. */
const RIPPLE_HEIGHT = 0.02;
/** World units a second. */
const RIPPLE_SPEED = 1.3;
const RIPPLE_WAVELENGTH = 0.32;
/** How far behind its front a ring train dies out, in world units. */
const RIPPLE_TRAIL = 0.5;
const RIPPLE_FADE_SECONDS = 1.1;
/** An age long past, for no ripple. */
const NO_RIPPLE = 1e4;

/**
 * Thin glass, nearly clear, that turns opaque where it reflects light or is seen edge on. It isn't
 * transmissive: transmission only sees opaque objects, so the cup's glass would hide its water.
 */
export function glassMaterial(): THREE.MeshPhysicalMaterial {
	const material = new THREE.MeshPhysicalMaterial({
		color: 0xffffff,
		metalness: 0,
		roughness: 0.04,
		transparent: true,
		opacity: 0.06,
		depthWrite: false,
		side: THREE.DoubleSide,
		envMapIntensity: 1.6,
	});
	material.onBeforeCompile = (shader) => {
		shader.fragmentShader = shader.fragmentShader.replace(
			'#include <opaque_fragment>',
			/* glsl */ `
			float glassEdge = pow(1.0 - saturate(abs(dot(normal, geometryViewDir))), 3.0);
			float glassShine = max(max(totalSpecular.r, totalSpecular.g), totalSpecular.b);
			diffuseColor.a = saturate(diffuseColor.a + 0.55 * glassEdge + 0.6 * glassShine);
			#include <opaque_fragment>`,
		);
	};
	return material;
}

type SurfaceUniforms = ReturnType<typeof surfaceUniforms>;

function surfaceUniforms(look: { thickness: number; foamColor: THREE.Color; foamDepth: number }) {
	return {
		uSurfaceNormal: { value: new THREE.Vector3(0, 1, 0) },
		uSurfaceLevel: { value: 0 },
		uWaveHeight: { value: 0 },
		uTime: { value: 0 },
		uThickness: { value: look.thickness },
		uFoamColor: { value: look.foamColor },
		uFoamDepth: { value: look.foamDepth },
		uColumnBottom: { value: 1e9 },
		uColumnTop: { value: 1e9 },
		uRippleCenter: { value: new THREE.Vector2() },
		uRippleAges: { value: new THREE.Vector2(NO_RIPPLE, NO_RIPPLE) },
		uRippleStrengths: { value: new THREE.Vector2() },
	};
}

/**
 * Turns a container's inner surface into liquid, adapted from Lexpartizan's Godot bottle shader.
 * The surface is shrunk away from the glass, and everything above the liquid's surface is cut
 * away. Back faces show through the cut and are shaded as the flat surface.
 */
function cutAtSurface(material: THREE.MeshPhysicalMaterial, uniforms: SurfaceUniforms) {
	material.onBeforeCompile = (shader) => {
		Object.assign(shader.uniforms, uniforms);
		shader.vertexShader = shader.vertexShader
			.replace(
				'#include <common>',
				/* glsl */ `#include <common>
				uniform float uThickness;
				varying vec3 vLiquidWorld;
				varying float vLiquidAlong;`,
			)
			.replace(
				'#include <begin_vertex>',
				/* glsl */ `#include <begin_vertex>
				transformed -= objectNormal * uThickness;
				vLiquidAlong = position.y;`,
			)
			.replace(
				'#include <project_vertex>',
				/* glsl */ `#include <project_vertex>
				vLiquidWorld = (modelMatrix * vec4(transformed, 1.0)).xyz;`,
			);
		shader.fragmentShader = shader.fragmentShader
			.replace(
				'#include <common>',
				/* glsl */ `#include <common>
				uniform vec3 uSurfaceNormal;
				uniform float uSurfaceLevel;
				uniform float uWaveHeight;
				uniform float uTime;
				uniform vec3 uFoamColor;
				uniform float uFoamDepth;
				uniform float uColumnBottom;
				uniform float uColumnTop;
				varying vec3 vLiquidWorld;
				varying float vLiquidAlong;
				uniform vec2 uRippleCenter;
				uniform vec2 uRippleAges;
				uniform vec2 uRippleStrengths;
				float liquidHeight;
				vec2 rippleSlope;

				float ring(vec2 across, float age, float strength) {
					float distanceOut = distance(across, uRippleCenter);
					float behind = age * ${glslFloat(RIPPLE_SPEED)} - distanceOut;
					if (behind <= 0.0 || strength <= 0.0) return 0.0;
					float envelope = smoothstep(0.0, 0.12, behind) * exp(-behind / ${glslFloat(RIPPLE_TRAIL)});
					float height = strength * ${glslFloat(RIPPLE_HEIGHT)} * exp(-age / ${glslFloat(RIPPLE_FADE_SECONDS)});
					return height * envelope / sqrt(0.4 + distanceOut)
						* sin(behind * ${glslFloat((2 * Math.PI) / RIPPLE_WAVELENGTH)});
				}

				float rippleHeight(vec2 across) {
					return ring(across, uRippleAges.x, uRippleStrengths.x)
						+ ring(across, uRippleAges.y, uRippleStrengths.y);
				}`,
			)
			.replace(
				'#include <clipping_planes_fragment>',
				/* glsl */ `#include <clipping_planes_fragment>
				vec2 across = vLiquidWorld.xz;
				float waves = 0.5 * sin(dot(across, vec2(9.0, 7.0)) + 3.1 * uTime)
					+ 0.5 * sin(dot(across, vec2(-6.0, 11.0)) - 2.3 * uTime);
				liquidHeight = dot(vLiquidWorld, uSurfaceNormal) - uSurfaceLevel - uWaveHeight * waves;
				if (vLiquidAlong > uColumnBottom) liquidHeight = min(liquidHeight, vLiquidAlong - uColumnTop);
				liquidHeight -= rippleHeight(across);
				if (liquidHeight > 0.0) discard;

				// A back face is seen through the surface: ripple the surface where the view crosses it.
				rippleSlope = vec2(0.0);
				if (!gl_FrontFacing) {
					vec3 view = normalize(vLiquidWorld - cameraPosition);
					float toSurface = (uSurfaceLevel - dot(cameraPosition, uSurfaceNormal)) / dot(view, uSurfaceNormal);
					vec2 onSurface = (cameraPosition + view * toSurface).xz;
					const float probe = 0.01;
					float here = rippleHeight(onSurface);
					rippleSlope = vec2(
						rippleHeight(onSurface + vec2(probe, 0.0)) - here,
						rippleHeight(onSurface + vec2(0.0, probe)) - here
					) / probe;
				}`,
			)
			.replace(
				'#include <color_fragment>',
				/* glsl */ `#include <color_fragment>
				float foam = gl_FrontFacing ? smoothstep(-uFoamDepth, 0.0, liquidHeight) : 0.6;
				diffuseColor.rgb = mix(diffuseColor.rgb, uFoamColor, foam);`,
			)
			.replace(
				'#include <normal_fragment_maps>',
				/* glsl */ `#include <normal_fragment_maps>
				if (!gl_FrontFacing) {
					vec3 surfaceNormal = normalize(uSurfaceNormal - vec3(rippleSlope.x, 0.0, rippleSlope.y));
					normal = normalize((viewMatrix * vec4(surfaceNormal, 0.0)).xyz);
				}`,
			);
	};
}

/**
 * Liquid inside a closed bottle mesh, whose own surface is the liquid's. Unlike the Godot shader,
 * which sets the level from the bottle's height, the level here keeps the liquid's volume, so
 * tipping the bottle pours the liquid along it.
 */
export class Liquid {
	readonly mesh: THREE.Mesh;

	#bottle: THREE.Mesh;
	#positions: Float32Array;
	#triangles: Uint32Array;
	#worldPositions: Float32Array;
	#volume = 0;

	#uniforms = surfaceUniforms({
		thickness: GLASS_THICKNESS,
		foamColor: FOAM_COLOR,
		foamDepth: FOAM_DEPTH,
	});

	#lastAngle?: number;
	#lastSpin = 0;
	#slosh = 0;
	#sloshSpeed = 0;

	constructor(bottle: THREE.Mesh) {
		this.#bottle = bottle;

		// Merging the split vertices gives smooth normals to shrink along, and a mesh whose open
		// edges can be found and capped.
		const shape = bottle.geometry.clone();
		for (const name of Object.keys(shape.attributes)) {
			if (name !== 'position') shape.deleteAttribute(name);
		}
		const geometry = mergeVertices(shape, 1e-4);
		geometry.computeVertexNormals();

		const capped = withCappedHoles(
			geometry.getAttribute('position').array as Float32Array,
			geometry.getIndex()!.array,
		);
		this.#positions = capped.positions;
		this.#triangles = capped.triangles;
		this.#worldPositions = new Float32Array(this.#positions.length);

		// Transmissive, like the water, so it is see-through and bends what's behind the bulb.
		const material = new THREE.MeshPhysicalMaterial({
			color: 0xff7a7a,
			// Its own glow keeps it red over a dark page, where there is little light to transmit.
			emissive: LIQUID_COLOR,
			emissiveIntensity: 0.35,
			roughness: 0.05,
			transmission: 1,
			ior: 1.42,
			thickness: 1.2,
			attenuationColor: LIQUID_COLOR,
			attenuationDistance: 1.6,
			clearcoat: 1,
			side: THREE.DoubleSide,
		});
		cutAtSurface(material, this.#uniforms);

		this.mesh = new THREE.Mesh(geometry, material);
		this.mesh.name = `${bottle.name} liquid`;
		bottle.add(this.mesh);

		this.#uniforms.uColumnBottom.value = NECK_BOTTOM;
		this.#uniforms.uColumnTop.value = NECK_BOTTOM;

		// The bottle is upright now: fill it to the base of the neck.
		bottle.updateWorldMatrix(true, false);
		this.#updateWorldPositions();
		const neckBase = new THREE.Vector3(0, NECK_BOTTOM, 0).applyMatrix4(bottle.matrixWorld);
		this.#volume = this.#volumeBelow(new THREE.Vector3(0, 1, 0), neckBase.y);
	}

	/**
	 * Moves the surface for the bottle's current pose. `angle` is the bottle's turn about the world
	 * X axis, in radians, and the bottle's world matrix must be up to date.
	 *
	 * `flow.climb`, from 0 to 1, is how far a column of liquid has climbed the neck. There is no inner
	 * tube to show it rising from, so it climbs from the bulb's surface and its volume isn't taken
	 * from the bulb. `flow.inBottle`, from 0 to 1, is the share of the liquid in the bottle; the rest
	 * has run on, out of sight, into the head.
	 */
	update(
		angle: number,
		seconds: number,
		deltaSeconds: number,
		flow: { climb: number; inBottle: number },
	) {
		this.#uniforms.uColumnTop.value = NECK_BOTTOM + (NECK_TOP - NECK_BOTTOM) * flow.climb;

		const dt = THREE.MathUtils.clamp(deltaSeconds, 1 / 240, 1 / 20);
		const spin = this.#lastAngle === undefined ? 0 : (angle - this.#lastAngle) / dt;
		this.#lastAngle = angle;

		// The surface is a damped pendulum that a change of spin knocks sideways.
		this.#sloshSpeed -= SLOSH_INERTIA * (spin - this.#lastSpin);
		this.#lastSpin = spin;
		this.#sloshSpeed += (-SLOSH_STIFFNESS * this.#slosh - SLOSH_DAMPING * this.#sloshSpeed) * dt;
		this.#slosh = THREE.MathUtils.clamp(this.#slosh + this.#sloshSpeed * dt, -MAX_SLOSH, MAX_SLOSH);

		const up = this.#uniforms.uSurfaceNormal.value.set(
			0,
			Math.cos(this.#slosh),
			Math.sin(this.#slosh),
		);
		this.#updateWorldPositions();
		this.#uniforms.uSurfaceLevel.value = this.#levelHolding(this.#volume * flow.inBottle, up);
		this.#uniforms.uWaveHeight.value = Math.min(
			0.05,
			0.012 * Math.abs(this.#sloshSpeed) + 0.06 * Math.abs(this.#slosh),
		);
		this.#uniforms.uTime.value = seconds;
	}

	#updateWorldPositions() {
		const m = this.#bottle.matrixWorld.elements;
		const local = this.#positions;
		const world = this.#worldPositions;
		for (let i = 0; i < local.length; i += 3) {
			const x = local[i],
				y = local[i + 1],
				z = local[i + 2];
			world[i] = m[0] * x + m[4] * y + m[8] * z + m[12];
			world[i + 1] = m[1] * x + m[5] * y + m[9] * z + m[13];
			world[i + 2] = m[2] * x + m[6] * y + m[10] * z + m[14];
		}
	}

	/** The surface level, along `up`, below which the bottle holds `volume`. */
	#levelHolding(volume: number, up: THREE.Vector3): number {
		let [low, high] = this.#heightRange(up);
		for (let step = 0; step < 18; step++) {
			const middle = (low + high) / 2;
			if (this.#volumeBelow(up, middle) < volume) low = middle;
			else high = middle;
		}
		return (low + high) / 2;
	}

	#heightRange(up: THREE.Vector3): [number, number] {
		const world = this.#worldPositions;
		let low = Infinity;
		let high = -Infinity;
		for (let i = 0; i < world.length; i += 3) {
			const height = up.x * world[i] + up.y * world[i + 1] + up.z * world[i + 2];
			low = Math.min(low, height);
			high = Math.max(high, height);
		}
		return [low, high];
	}

	/**
	 * The bottle's volume below the plane at `level` along `up`. Each triangle, clipped to below
	 * the plane, makes a tetrahedron with a point on the plane. The cut's cap lies in the plane, so
	 * its tetrahedra are flat and it can be left out.
	 */
	#volumeBelow(up: THREE.Vector3, level: number): number {
		const world = this.#worldPositions;
		const triangles = this.#triangles;
		const ox = up.x * level,
			oy = up.y * level,
			oz = up.z * level;
		const clipped: number[] = [];
		let volume = 0;

		for (let t = 0; t < triangles.length; t += 3) {
			clipped.length = 0;
			for (let corner = 0; corner < 3; corner++) {
				const a = triangles[t + corner] * 3;
				const b = triangles[t + ((corner + 1) % 3)] * 3;
				const ax = world[a] - ox,
					ay = world[a + 1] - oy,
					az = world[a + 2] - oz;
				const bx = world[b] - ox,
					by = world[b + 1] - oy,
					bz = world[b + 2] - oz;
				const da = up.x * ax + up.y * ay + up.z * az;
				const db = up.x * bx + up.y * by + up.z * bz;
				if (da <= 0) clipped.push(ax, ay, az);
				if (da <= 0 !== db <= 0) {
					const s = da / (da - db);
					clipped.push(ax + s * (bx - ax), ay + s * (by - ay), az + s * (bz - az));
				}
			}
			for (let i = 3; i + 3 < clipped.length; i += 3) {
				volume += tetrahedronVolume(clipped, 0, i, i + 3);
			}
		}
		return volume;
	}
}

/**
 * Still water in an upright glass whose walls are modelled with thickness, so the mesh encloses
 * the glass rather than the space inside it. The water's surface is the glass's inner wall and
 * floor, turned to face out of the water.
 */
export class Water {
	readonly mesh: THREE.Mesh;

	#uniforms = surfaceUniforms({
		thickness: 0.01,
		foamColor: WATER_FOAM_COLOR,
		foamDepth: 0.05,
	});

	/** `level` is the water's height in the glass's own units. */
	constructor(glass: THREE.Mesh, level: number) {
		// Transmission refracts what's behind the cup, which needs an opaque backdrop to bend.
		const material = new THREE.MeshPhysicalMaterial({
			color: 0xeef8ff,
			roughness: 0,
			transmission: 1,
			ior: 1.33,
			thickness: 3,
			attenuationColor: WATER_COLOR,
			attenuationDistance: 14,
			side: THREE.DoubleSide,
		});
		cutAtSurface(material, this.#uniforms);

		this.mesh = new THREE.Mesh(innerSurface(glass.geometry, level), material);
		this.mesh.name = `${glass.name} water`;
		glass.add(this.mesh);

		glass.updateWorldMatrix(true, false);
		this.#uniforms.uSurfaceLevel.value = new THREE.Vector3(0, level, 0).applyMatrix4(
			glass.matrixWorld,
		).y;
		this.#uniforms.uWaveHeight.value = 0.004;
	}

	/**
	 * `ripples` are the rings spreading from `rippleCenter`, a point in the world over the water:
	 * how long ago each started, in seconds, and how strong it is.
	 */
	update(seconds: number, ripples: { age: number; strength: number }[] = []) {
		this.#uniforms.uTime.value = seconds;
		const ages = this.#uniforms.uRippleAges.value;
		const strengths = this.#uniforms.uRippleStrengths.value;
		ages.set(ripples[0]?.age ?? NO_RIPPLE, ripples[1]?.age ?? NO_RIPPLE);
		strengths.set(ripples[0]?.strength ?? 0, ripples[1]?.strength ?? 0);
	}

	set rippleCenter(point: THREE.Vector3) {
		this.#uniforms.uRippleCenter.value.set(point.x, point.z);
	}
}

function glslFloat(value: number): string {
	return Number.isInteger(value) ? `${value}.0` : `${value}`;
}

/**
 * The faces of an upright glass that face its axis (the inner wall) or face up below `level`
 * (the floor), wound to face away from the axis, with smooth normals.
 */
function innerSurface(geometry: THREE.BufferGeometry, level: number): THREE.BufferGeometry {
	const positions = geometry.getAttribute('position');
	const index = geometry.getIndex();
	const corner = (t: number) => (index ? index.getX(t) : t);
	const count = index ? index.count : positions.count;

	const a = new THREE.Vector3(),
		b = new THREE.Vector3(),
		c = new THREE.Vector3();
	const normal = new THREE.Vector3();
	const inner: number[] = [];
	for (let t = 0; t < count; t += 3) {
		a.fromBufferAttribute(positions, corner(t));
		b.fromBufferAttribute(positions, corner(t + 1));
		c.fromBufferAttribute(positions, corner(t + 2));
		THREE.Triangle.getNormal(a, b, c, normal);
		const x = (a.x + b.x + c.x) / 3,
			y = (a.y + b.y + c.y) / 3,
			z = (a.z + b.z + c.z) / 3;
		const outward = (normal.x * x + normal.z * z) / (Math.hypot(x, z) || 1);
		const isWall = outward < -0.3;
		const isFloor = normal.y > 0.7 && y < level;
		if (isWall || isFloor) inner.push(...a.toArray(), ...c.toArray(), ...b.toArray());
	}

	const surface = new THREE.BufferGeometry();
	surface.setAttribute('position', new THREE.Float32BufferAttribute(inner, 3));
	const merged = mergeVertices(surface, 1e-4);
	merged.computeVertexNormals();
	return merged;
}

function tetrahedronVolume(points: number[], a: number, b: number, c: number): number {
	const ax = points[a],
		ay = points[a + 1],
		az = points[a + 2];
	const bx = points[b],
		by = points[b + 1],
		bz = points[b + 2];
	const cx = points[c],
		cy = points[c + 1],
		cz = points[c + 2];
	return (ax * (by * cz - bz * cy) - ay * (bx * cz - bz * cx) + az * (bx * cy - by * cx)) / 6;
}

/**
 * The mesh's triangles, plus a fan over each open edge loop (the bottle's neck is open into the
 * head), so the volume of liquid that pours into the neck can be measured.
 */
function withCappedHoles(
	positions: Float32Array,
	index: ArrayLike<number>,
): { positions: Float32Array; triangles: Uint32Array } {
	const directed = new Set<string>();
	for (let t = 0; t < index.length; t += 3) {
		for (let e = 0; e < 3; e++) directed.add(`${index[t + e]}>${index[t + ((e + 1) % 3)]}`);
	}
	const open: [number, number][] = [];
	for (const edge of directed) {
		const [a, b] = edge.split('>').map(Number);
		if (!directed.has(`${b}>${a}`)) open.push([a, b]);
	}

	const triangles = Array.from(index);
	if (open.length === 0) return { positions, triangles: Uint32Array.from(triangles) };

	// The neck has one hole, so a single fan around its centre closes it.
	const centre = new THREE.Vector3();
	for (const [a] of open) {
		centre.x += positions[a * 3];
		centre.y += positions[a * 3 + 1];
		centre.z += positions[a * 3 + 2];
	}
	centre.divideScalar(open.length);
	const centreIndex = positions.length / 3;
	for (const [a, b] of open) triangles.push(b, a, centreIndex);

	const extended = new Float32Array(positions.length + 3);
	extended.set(positions);
	extended.set(centre.toArray(), positions.length);
	return { positions: extended, triangles: Uint32Array.from(triangles) };
}
