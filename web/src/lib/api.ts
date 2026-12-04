import { note, shortPath } from './diagnostics';
import { session } from './session.svelte';
import { vaihdaYksityinen, yksityinen } from './yksityinen.svelte';

export class ApiError extends Error {
	constructor(
		public status: number,
		public code: string,
		public data: Record<string, unknown> | null
	) {
		super(code);
	}
}

export async function api<T = unknown>(
	method: string,
	path: string,
	body?: unknown,
	opts: { keepalive?: boolean; headers?: Record<string, string> } = {}
): Promise<T> {
	const headers: Record<string, string> = { Accept: 'application/json', ...(opts.headers ?? {}) };
	if (body !== undefined) headers['Content-Type'] = 'application/json';
	if (method !== 'GET' && session.me?.csrf) headers['X-CSRF-Token'] = session.me.csrf;
	// 0.9.0: yksityinen tila (ei tilan omiin reitteihin: avaus ja lukitus tehdään tavallisena profiilina).
	if (yksityinen.paalla && !path.startsWith('/api/yksityinen')) headers['X-Deplex-Yksityinen'] = '1';
	let res: Response;
	try {
		res = await fetch(path, {
			method,
			headers,
			body: body !== undefined ? JSON.stringify(body) : undefined,
			credentials: 'same-origin',
			keepalive: opts.keepalive
		});
	} catch (e) {
		note('verkko', `${method} ${shortPath(path)}: ${e instanceof Error ? e.message : String(e)}`);
		throw e;
	}
	return handle<T>(res, method, path);
}

/** Tiedoston lähetys sellaisenaan (esim. profiilikuva); sisältötyyppi tiedostosta. */
export async function putBlob<T = unknown>(path: string, blob: Blob): Promise<T> {
	const headers: Record<string, string> = { Accept: 'application/json', 'Content-Type': blob.type || 'application/octet-stream' };
	if (session.me?.csrf) headers['X-CSRF-Token'] = session.me.csrf;
	const res = await fetch(path, { method: 'PUT', headers, body: blob, credentials: 'same-origin' });
	return handle<T>(res, 'PUT', path);
}

/** beta.39: tiedoston lähetys POST-pyynnön runkona (oma tekstitystiedosto). */
export async function postBlob<T = unknown>(path: string, blob: Blob): Promise<T> {
	const headers: Record<string, string> = { Accept: 'application/json', 'Content-Type': 'application/octet-stream' };
	if (session.me?.csrf) headers['X-CSRF-Token'] = session.me.csrf;
	const res = await fetch(path, { method: 'POST', headers, body: blob, credentials: 'same-origin' });
	return handle<T>(res, 'POST', path);
}

async function handle<T>(res: Response, method: string, path: string): Promise<T> {
	const data = res.status === 204 ? null : await res.json().catch(() => null);
	if (!res.ok) {
		const code = (data && typeof data.error === 'string' ? data.error : 'error') as string;
		note('api', `${method} ${shortPath(path)} → ${res.status} ${code}`);
		if (res.status === 401) session.loggedOut();
		if (res.status === 409 && code === 'profile_required') session.profileLost();
		// B15 (beta.43.6): pyyntö kuului edelliselle profiilille (vaihto toisessa välilehdessä tai kesken latauksen).
		if (res.status === 409 && code === 'profile_changed') session.refresh();
		// 0.9.0: yksityinen tila lukittui (aika umpeen, toinen välilehti, profiilin vaihto): takaisin tavalliseen näkymään.
		if (res.status === 403 && data?.message === 'yksityinen_lukittu' && yksityinen.paalla) vaihdaYksityinen(false);
		throw new ApiError(res.status, code, data);
	}
	return data as T;
}

export const get = <T = unknown>(path: string) => api<T>('GET', path);
export const post = <T = unknown>(path: string, body?: unknown) => api<T>('POST', path, body ?? {});
export const put = <T = unknown>(path: string, body?: unknown) => api<T>('PUT', path, body ?? {});
export const patch = <T = unknown>(path: string, body?: unknown) => api<T>('PATCH', path, body ?? {});
export const del = <T = unknown>(path: string) => api<T>('DELETE', path);

/** Kuvaosoite pyydetyllä leveydellä (laitteen pikselitiheys huomioiden). */
export function sized(url: string | null | undefined, width: number): string | undefined {
	if (!url) return undefined;
	const dpr = Math.min(window.devicePixelRatio || 1, 2);
	const w = Math.round((width * dpr) / 40) * 40;
	return `${url}${url.includes('?') ? '&' : '?'}w=${w}`;
}
