/// <reference types="@sveltejs/kit" />
/// <reference no-default-lib="true"/>
/// <reference lib="esnext" />
/// <reference lib="webworker" />
// Deplex 0.28.0 (Median 1.15.0:sta): matkalataukset. Service worker tekee vain kaksi asiaa:
// 1. Sovelluksen kuori (index.html ja käännetyt tiedostot) välimuistiin, jotta Deplex aukeaa ilman verkkoa.
//    Sivun avaus kysyy aina ensin verkosta (4 s), joten verkon ollessa päällä uusin versio latautuu.
// 2. `/paikallinen/<nimi>`: ladatut tiedostot puhelimen muistista (OPFS), video tavualueina (206), kuten iOS vaatii.
// Kaikki muu (rajapinta, kirjautuminen, striimit, kuvat, Samsungin kevyt sovellus) kulkee ohi koskemattomana.
import { build, files, version } from '$service-worker';

const sw = self as unknown as ServiceWorkerGlobalScope;
const VALIMUISTI = `deplex-kuori-${version}`;
const KUORI = '/';
const TIEDOSTOT = ['/manifest.webmanifest', '/icon-192.png', '/icon-512.png', '/apple-touch-icon.png', '/favicon.svg', '/lataaja.js'].filter((f) =>
	files.includes(f)
);
const OHI = ['/api/', '/auth/', '/stream/', '/img/', '/pelikuva/', '/kevyt/', '/sisainen/', '/.well-known/', '/healthz', '/readyz'];

sw.addEventListener('install', (e) => {
	e.waitUntil(
		(async () => {
			const c = await caches.open(VALIMUISTI);
			await c.addAll([...build, ...TIEDOSTOT]);
			// Kuori erikseen: jos se ei onnistu (esim. katko), asennus ei kaadu; seuraava avaus yrittää uudelleen.
			try {
				const r = await fetch(KUORI, { cache: 'no-store', credentials: 'same-origin' });
				if (r.ok) await c.put(KUORI, r);
			} catch {
				/* kuori tallennetaan seuraavalla avauksella */
			}
			await sw.skipWaiting();
		})()
	);
});

sw.addEventListener('activate', (e) => {
	e.waitUntil(
		(async () => {
			for (const k of await caches.keys()) if (k.startsWith('deplex-kuori-') && k !== VALIMUISTI) await caches.delete(k);
			await sw.clients.claim();
		})()
	);
});

sw.addEventListener('fetch', (e) => {
	const req = e.request;
	if (req.method !== 'GET' && req.method !== 'HEAD') return;
	const url = new URL(req.url);
	if (url.origin !== sw.location.origin) return;
	if (url.pathname.startsWith('/paikallinen/')) {
		e.respondWith(paikallinen(req, decodeURIComponent(url.pathname.slice('/paikallinen/'.length))));
		return;
	}
	if (OHI.some((p) => url.pathname.startsWith(p))) return;
	if (req.mode === 'navigate') {
		e.respondWith(avaus(req));
		return;
	}
	if (build.includes(url.pathname) || TIEDOSTOT.includes(url.pathname)) {
		e.respondWith(caches.match(url.pathname).then((r) => r ?? fetch(req)));
	}
});

/** Sivun avaus: verkko ensin (4 s), sitten tallennettu kuori. Onnistunut avaus päivittää kuoren. */
async function avaus(req: Request): Promise<Response> {
	const ohjain = new AbortController();
	const ajastin = setTimeout(() => ohjain.abort(), 4000);
	try {
		const r = await fetch(req, { signal: ohjain.signal });
		clearTimeout(ajastin);
		const tyyppi = r.headers.get('content-type') ?? '';
		if (r.ok && tyyppi.includes('text/html') && !r.redirected) {
			const kopio = r.clone();
			caches.open(VALIMUISTI).then((c) => c.put(KUORI, kopio)).catch(() => {});
		}
		return r;
	} catch {
		clearTimeout(ajastin);
		const m = await caches.match(KUORI);
		return m ?? new Response('Deplex is not available without a connection.', { status: 503, headers: { 'Content-Type': 'text/plain; charset=utf-8' } });
	}
}

function tyyppi(nimi: string): string {
	if (nimi.endsWith('.vtt')) return 'text/vtt; charset=utf-8';
	if (nimi.endsWith('.jpg')) return 'image/jpeg';
	return 'video/mp4';
}

/** Ladattu tiedosto muistista; video pyydetyn tavualueen mukaan (iOS: 206 ja Content-Range). */
async function paikallinen(req: Request, nimi: string): Promise<Response> {
	try {
		if (!/^dl-[a-z0-9.-]{1,120}$/.test(nimi)) return new Response('nimi', { status: 400 });
		const juuri = await navigator.storage.getDirectory();
		const f = await (await juuri.getFileHandle(nimi)).getFile();
		const koko = f.size;
		const otsakkeet: Record<string, string> = { 'Content-Type': tyyppi(nimi), 'Accept-Ranges': 'bytes', 'Cache-Control': 'no-store' };
		const alue = req.headers.get('range');
		if (!alue) return new Response(req.method === 'HEAD' ? null : f, { status: 200, headers: { ...otsakkeet, 'Content-Length': String(koko) } });
		const m = /^bytes=(\d*)-(\d*)$/.exec(alue.trim());
		let alku: number | undefined;
		let loppu = koko - 1;
		if (m && m[1] === '' && m[2] !== '') {
			alku = Math.max(0, koko - Number(m[2]));
		} else if (m && m[1] !== '') {
			alku = Number(m[1]);
			loppu = m[2] === '' ? koko - 1 : Math.min(Number(m[2]), koko - 1);
		}
		if (alku === undefined || alku >= koko || alku > loppu) {
			return new Response(null, { status: 416, headers: { 'Content-Range': `bytes */${koko}` } });
		}
		return new Response(req.method === 'HEAD' ? null : f.slice(alku, loppu + 1), {
			status: 206,
			headers: { ...otsakkeet, 'Content-Length': String(loppu - alku + 1), 'Content-Range': `bytes ${alku}-${loppu}/${koko}` }
		});
	} catch (err) {
		return new Response('ei muistissa: ' + String((err as Error)?.message ?? err), { status: 404 });
	}
}
