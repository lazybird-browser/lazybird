// The downloads page shows the newest published release on GitHub, read when the site is built: a new release shows
// once the site is built again.

const REPOSITORY = 'lazybird-browser/lazybird';

export const RELEASES_URL = `https://github.com/${REPOSITORY}/releases`;

export type System = 'macos' | 'linux';

export interface Download {
	system: System;
	architecture: string;
	format: string;
	description: string;
	fileName: string;
	url: string;
	size: number;
	sha256?: string;
}

export interface Release {
	/** Such as `2026.12.0`: the year, the month, and the number of the release in that month. */
	version: string;
	publishedAt: Date;
	url: string;
	downloads: Download[];
}

interface GitHubAsset {
	name: string;
	browser_download_url: string;
	size: number;
	digest?: string | null;
}

interface GitHubRelease {
	tag_name: string;
	html_url: string;
	published_at: string;
	assets: GitHubAsset[];
}

const FORMATS: { suffix: string; format: string; description: string }[] = [
	{ suffix: '.dmg', format: 'DMG', description: 'Disk image' },
	{ suffix: '.AppImage', format: 'AppImage', description: 'Any distribution' },
	{ suffix: '.deb', format: '.deb', description: 'Ubuntu and Debian' },
	{ suffix: '.rpm', format: '.rpm', description: 'Fedora' },
	{ suffix: '.tar.gz', format: '.tar.gz', description: 'Unpack and run' },
];

const ARCHITECTURES: { pattern: RegExp; name: string }[] = [
	{ pattern: /arm64|aarch64/, name: 'ARM64' },
	{ pattern: /x86_64|amd64/, name: 'x86-64' },
];

/** What an asset of a release is, from its name, such as `Lazybird-2026.12.0-macos-arm64.dmg`; null for others. */
function download(asset: GitHubAsset): Download | null {
	const name = asset.name.toLowerCase();
	const system = name.includes('macos') ? 'macos' : name.includes('linux') ? 'linux' : null;
	const format = FORMATS.find(({ suffix }) => name.endsWith(suffix.toLowerCase()));
	const architecture = ARCHITECTURES.find(({ pattern }) => pattern.test(name));
	if (!system || !format || !architecture) return null;
	return {
		system,
		architecture:
			system === 'macos' && architecture.name === 'ARM64' ? 'Apple silicon' : architecture.name,
		format: format.format,
		description: format.description,
		fileName: asset.name,
		url: asset.browser_download_url,
		size: asset.size,
		sha256: asset.digest?.startsWith('sha256:') ? asset.digest.slice('sha256:'.length) : undefined,
	};
}

let latest: Promise<Release | null> | undefined;

/** The newest published release, or null while there is none. */
export function latestRelease(): Promise<Release | null> {
	latest ??= fetchLatestRelease();
	return latest;
}

async function fetchLatestRelease(): Promise<Release | null> {
	const headers: Record<string, string> = {
		Accept: 'application/vnd.github+json',
		'User-Agent': 'lazybird-website',
	};
	// Builds that share an address, as CI's do, soon reach GitHub's limit for requests without a token.
	if (process.env.GITHUB_TOKEN) headers.Authorization = `Bearer ${process.env.GITHUB_TOKEN}`;
	const response = await fetch(`https://api.github.com/repos/${REPOSITORY}/releases/latest`, {
		headers,
	});
	// A failed request stops the build, so that it doesn't publish a page without the downloads there are.
	if (response.status === 404) return null;
	if (!response.ok) {
		throw new Error(`GitHub answered ${response.status} for the latest release of ${REPOSITORY}.`);
	}
	const release = (await response.json()) as GitHubRelease;
	return {
		version: release.tag_name.replace(/^v/, ''),
		publishedAt: new Date(release.published_at),
		url: release.html_url,
		downloads: release.assets.flatMap((asset) => download(asset) ?? []),
	};
}

export function formatSize(bytes: number): string {
	return `${Math.round(bytes / 2 ** 20)} MiB`;
}

export function formatDate(date: Date): string {
	return date.toLocaleDateString('en-GB', {
		day: 'numeric',
		month: 'long',
		year: 'numeric',
		timeZone: 'UTC',
	});
}
