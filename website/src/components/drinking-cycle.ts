/**
 * The drinking bird's tilt over its cycle. While the bird stands, its wet head cools, the vapour in
 * it condenses, and the liquid climbs the neck, so the bird leans further forward while its swing
 * dies down, until it topples and dips its beak. Tipped, the liquid drains back to the bulb, and the
 * bird swings upright again.
 */

/** Tilt in degrees when the beak is in the water. */
export const DIPPED_DEGREES = 73;
const DRINK_SECONDS = 3;
/** From tipping back to dipping again. */
const STAND_SECONDS = 10;
const FALL_SECONDS = 0.7;
/** How far the bird leans forward just before it topples. */
const LEAN_DEGREES = 22;
const SWING_PERIOD_SECONDS = 1.3;
/** The bob while drinking. Whole bobs fit in `DRINK_SECONDS`, so it ends at rest. */
const BOB_DEGREES = 1.2;
const BOB_PERIOD_SECONDS = DRINK_SECONDS / 2;

/**
 * The share of the liquid left in the bottle while the bird drinks. The bird only tips to 73°, so its
 * neck still slopes up to the head; draining this much stands in for the liquid running into it.
 */
const DRAINED_SHARE = 0.4;
/** How fast the liquid runs into the head, and back. */
const DRAIN_SECONDS = 0.4;

export const CYCLE_SECONDS = DRINK_SECONDS + STAND_SECONDS;
/** Where a visitor first sees the cycle: leaning, a few seconds before it dips. */
export const START_SECONDS = CYCLE_SECONDS - 4;

export function tiltDegrees(seconds: number): number {
	const t = ((seconds % CYCLE_SECONDS) + CYCLE_SECONDS) % CYCLE_SECONDS;

	if (t < DRINK_SECONDS) {
		// The beak hits the water and bounces a little, then bobs as it drinks.
		const bounce = 3 * Math.exp(-t / 0.12) * Math.abs(Math.sin((t * 2 * Math.PI) / 0.25));
		const bob = (BOB_DEGREES / 2) * (1 - Math.cos((t * 2 * Math.PI) / BOB_PERIOD_SECONDS));
		return DIPPED_DEGREES - bounce - bob;
	}

	const standing = t - DRINK_SECONDS;
	const swingSeconds = STAND_SECONDS - FALL_SECONDS;
	const lean = (progress: number) => LEAN_DEGREES * progress ** 3;

	if (standing < swingSeconds) {
		// The draining liquid damps the first swing back hard, so it stops short of the cup.
		const envelope = 0.75 * Math.exp(-standing / 0.45) + 0.25 * Math.exp(-standing / 3.5);
		const swing = Math.cos((standing * 2 * Math.PI) / SWING_PERIOD_SECONDS);
		return lean(standing / swingSeconds) + DIPPED_DEGREES * envelope * swing;
	}

	const falling = (standing - swingSeconds) / FALL_SECONDS;
	return lean(1) + (DIPPED_DEGREES - lean(1)) * falling ** 3;
}

/** The share of the liquid in the bottle: it runs into the head as the beak dips, and back after. */
export function inBottle(seconds: number): number {
	const t = ((seconds % CYCLE_SECONDS) + CYCLE_SECONDS) % CYCLE_SECONDS;
	const runs = (since: number) => (1 - DRAINED_SHARE) * Math.exp(-since / DRAIN_SECONDS);
	if (t < DRINK_SECONDS) return DRAINED_SHARE + runs(t);
	return 1 - runs(t - DRINK_SECONDS);
}

/**
 * How far up the neck the liquid has climbed, from 0 to 1. It climbs while the bird stands, and
 * drains into the head as the bird topples.
 */
export function climb(seconds: number): number {
	const t = ((seconds % CYCLE_SECONDS) + CYCLE_SECONDS) % CYCLE_SECONDS;
	if (t < DRINK_SECONDS) return 0;
	const standing = t - DRINK_SECONDS;
	const swingSeconds = STAND_SECONDS - FALL_SECONDS;
	if (standing < swingSeconds) return (standing / swingSeconds) ** 1.2;
	return 1 - (standing - swingSeconds) / FALL_SECONDS;
}

/** The beak meets the water this long before the bird is fully down. */
const SPLASH_LEAD_SECONDS = 0.06;

/**
 * The rings on the water: one from the beak hitting it, and a weaker one from the beak leaving it.
 * Each is how long ago it started, in seconds, and how strong it is.
 */
export function ripples(seconds: number): { age: number; strength: number }[] {
	const t = ((seconds % CYCLE_SECONDS) + CYCLE_SECONDS) % CYCLE_SECONDS;
	return [
		{ age: (t + SPLASH_LEAD_SECONDS) % CYCLE_SECONDS, strength: 1 },
		{ age: (t - DRINK_SECONDS + CYCLE_SECONDS) % CYCLE_SECONDS, strength: 0.5 },
	];
}
