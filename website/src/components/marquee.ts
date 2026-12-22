import * as THREE from 'three';

/** Scroll speed, in row heights per second. */
const SCROLL_SPEED = 0.12;
/** Space after each word, in row heights. */
const GAP = 0.35;

/**
 * A row of huge letters that scrolls across the back of the scene. It is drawn inside the scene,
 * as an opaque full-screen backdrop, so that the water's transmission refracts it.
 */
export class Marquee {
	readonly mesh: THREE.Mesh;

	#letters: THREE.CanvasTexture;
	#uniforms = {
		uLetters: { value: null as THREE.Texture | null },
		uLettersAspect: { value: 1 },
		uViewport: { value: new THREE.Vector2(1, 1) },
		uScroll: { value: 0 },
		uRowCenter: { value: 0 },
		uRowHeight: { value: 1 },
		uBackground: { value: new THREE.Color() },
		uInk: { value: new THREE.Color() },
	};

	constructor(word: string, fontFamily: string) {
		this.#letters = drawLetters(word, fontFamily);
		this.#uniforms.uLetters.value = this.#letters;
		this.#uniforms.uLettersAspect.value = this.#letters.image.width / this.#letters.image.height;

		const material = new THREE.ShaderMaterial({
			uniforms: this.#uniforms,
			depthTest: false,
			depthWrite: false,
			vertexShader: /* glsl */ `
				varying vec2 vScreen;
				void main() {
					vScreen = position.xy * 0.5 + 0.5;
					gl_Position = vec4(position.xy, 1.0, 1.0);
				}`,
			fragmentShader: /* glsl */ `
				uniform sampler2D uLetters;
				uniform float uLettersAspect;
				uniform vec2 uViewport;
				uniform float uScroll;
				uniform float uRowCenter;
				uniform float uRowHeight;
				uniform vec3 uBackground;
				uniform vec3 uInk;
				varying vec2 vScreen;
				void main() {
					vec2 pixel = vScreen * uViewport;
					float across = (pixel.x + uScroll) / (uRowHeight * uLettersAspect);
					float up = (pixel.y - uRowCenter) / uRowHeight + 0.5;
					// The texture's top and bottom rows are blank, so clamping blanks the rest of the
					// screen. Cutting outside the row instead would blur its edges to the smallest mipmap.
					float ink = texture2D(uLetters, vec2(across, up)).a;
					gl_FragColor = vec4(mix(uBackground, uInk, ink), 1.0);
					#include <colorspace_fragment>
				}`,
		});

		this.mesh = new THREE.Mesh(new THREE.PlaneGeometry(2, 2), material);
		this.mesh.name = 'Marquee';
		this.mesh.frustumCulled = false;
		this.mesh.renderOrder = -1;
	}

	/** Colours as CSS colours, such as the page's computed background and text colours. */
	setColors(background: string, ink: string) {
		this.#uniforms.uBackground.value.setStyle(background);
		this.#uniforms.uInk.value.setStyle(ink);
	}

	/** Sizes in CSS pixels; `rowCenter` is measured up from the bottom of the viewport. */
	layout(viewportWidth: number, viewportHeight: number, rowCenter: number, rowHeight: number) {
		this.#uniforms.uViewport.value.set(viewportWidth, viewportHeight);
		this.#uniforms.uRowCenter.value = rowCenter;
		this.#uniforms.uRowHeight.value = rowHeight;
	}

	update(seconds: number) {
		const height = this.#uniforms.uRowHeight.value;
		const repeat = height * this.#uniforms.uLettersAspect.value;
		this.#uniforms.uScroll.value = (seconds * SCROLL_SPEED * height) % repeat;
	}

	dispose() {
		this.#letters.dispose();
		this.mesh.geometry.dispose();
		(this.mesh.material as THREE.Material).dispose();
	}
}

/** One copy of the word and the gap after it, filling the texture's height, to repeat across. */
function drawLetters(word: string, fontFamily: string): THREE.CanvasTexture {
	const height = 512;
	const canvas = document.createElement('canvas');
	const context = canvas.getContext('2d')!;
	const font = (size: number) => `800 ${size}px ${fontFamily}`;

	context.font = font(100);
	const sample = context.measureText(word);
	const sampleHeight = sample.actualBoundingBoxAscent + sample.actualBoundingBoxDescent;
	const size = (100 * height * 0.92) / sampleHeight;

	context.font = font(size);
	const metrics = context.measureText(word);
	canvas.width = Math.ceil(metrics.width + GAP * height);
	canvas.height = height;

	// Resizing the canvas resets its state.
	context.font = font(size);
	context.fillStyle = '#fff';
	const inkHeight = metrics.actualBoundingBoxAscent + metrics.actualBoundingBoxDescent;
	context.fillText(word, 0, (height - inkHeight) / 2 + metrics.actualBoundingBoxAscent);

	const texture = new THREE.CanvasTexture(canvas);
	texture.wrapS = THREE.RepeatWrapping;
	texture.anisotropy = 4;
	return texture;
}
