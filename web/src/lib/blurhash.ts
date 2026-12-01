import { decode } from 'blurhash';

const cache = new Map<string, string>();

/** Blurhash pieneksi data-URL-kuvaksi, joka näkyy ennen oikeaa kuvaa. */
export function blurhashUrl(hash: string | null | undefined, w = 24, h = 36): string | undefined {
	if (!hash) return undefined;
	const key = `${hash}:${w}x${h}`;
	const hit = cache.get(key);
	if (hit) return hit;
	try {
		const pixels = decode(hash, w, h);
		const canvas = document.createElement('canvas');
		canvas.width = w;
		canvas.height = h;
		const ctx = canvas.getContext('2d');
		if (!ctx) return undefined;
		const img = ctx.createImageData(w, h);
		img.data.set(pixels);
		ctx.putImageData(img, 0, 0);
		const url = canvas.toDataURL('image/png');
		if (cache.size > 400) cache.clear();
		cache.set(key, url);
		return url;
	} catch {
		return undefined;
	}
}
