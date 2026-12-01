// beta.62 (päätös 11.11.2026, valinta A): mainoskatkon taustat. Selain piirtää kuvan ja tuottaa äänen itse
// (canvas + Web Audio), joten videotiedostoja, latauksia tai lisenssejä ei tarvita ja teemat toimivat heti.

export type Teema = 'sumu' | 'takka' | 'revontulet' | 'avaruus';
export const TEEMAT: Teema[] = ['sumu', 'takka', 'revontulet', 'avaruus'];

/** `paluu`: palataanko lähetykseen itsestään, kun ohjelma jatkuu (beta.63). */
export type Valinta = { teema: Teema; aani: boolean; paluu: boolean };
const OLETUS: Valinta = { teema: 'takka', aani: true, paluu: true };

const avain = (profiili: string) => `media.katko.${profiili}`;

/** Profiilin muistettu valinta tällä laitteella; `null` = ei muistettua valintaa. */
export function muistettu(profiili: string | undefined): Valinta | null {
	if (!profiili) return null;
	try {
		const v = JSON.parse(localStorage.getItem(avain(profiili)) ?? 'null') as Partial<Valinta> | null;
		if (v && TEEMAT.includes(v.teema as Teema)) return { teema: v.teema as Teema, aani: v.aani !== false, paluu: v.paluu !== false };
	} catch {
		/* yksityinen selaus tai rikkinäinen arvo: ei muistettua valintaa */
	}
	return null;
}

export function muista(profiili: string | undefined, v: Valinta | null): void {
	if (!profiili) return;
	try {
		if (v) localStorage.setItem(avain(profiili), JSON.stringify(v));
		else localStorage.removeItem(avain(profiili));
	} catch {
		/* tallennus ei onnistu: valinta pätee vain tämän katkon ajan */
	}
}

export const oletus = (): Valinta => ({ ...OLETUS });

// beta.66: mainoskatko alkaa itsestään (vain kanavilla, joilla se on mitattu luotettavaksi). Valinta tallentuu
// heti profiilille tälle laitteelle, erillään "Muista valintani" -valinnasta: pois kytketty pysyy pois.
const alkuAvain = (profiili: string) => `media.katko.alku.${profiili}`;

export function autoAlku(profiili: string | undefined): boolean {
	if (!profiili) return true;
	try {
		return localStorage.getItem(alkuAvain(profiili)) !== '0';
	} catch {
		return true;
	}
}

export function asetaAutoAlku(profiili: string | undefined, paalla: boolean): void {
	if (!profiili) return;
	try {
		if (paalla) localStorage.removeItem(alkuAvain(profiili));
		else localStorage.setItem(alkuAvain(profiili), '0');
	} catch {
		/* tallennus ei onnistu: valinta pätee tämän katselun ajan */
	}
}

// ------------------------------------------------------------------ kuva

type Piirto = (ctx: CanvasRenderingContext2D, w: number, h: number, t: number) => void;

/** Takkatuli: klassinen tulisimulaatio pienellä ruudukolla, skaalataan pehmeästi koko ruudulle. */
function takka(): Piirto {
	const W = 96;
	const H = 54;
	const tuli = new Uint8Array(W * H);
	const pieni = document.createElement('canvas');
	pieni.width = W;
	pieni.height = H;
	const pctx = pieni.getContext('2d')!;
	const kuva = pctx.createImageData(W, H);
	const vari = (v: number): [number, number, number] => {
		const x = v / 255;
		return [Math.min(255, x * 3 * 255), Math.min(255, Math.max(0, x * 3 - 1) * 255), Math.min(255, Math.max(0, x * 3 - 2) * 200)];
	};
	const askel = () => {
		for (let x = 0; x < W; x++) {
			// Hiillos: keskellä kuumempi, reunoilla matalampi.
			const keski = 1 - Math.abs(x / W - 0.5) * 1.6;
			tuli[(H - 1) * W + x] = Math.max(0, Math.min(255, 150 + keski * 105 - Math.random() * 60));
		}
		for (let y = 0; y < H - 1; y++) {
			for (let x = 0; x < W; x++) {
				const alla = (y + 1) * W + ((x + ((Math.random() * 3) | 0) - 1 + W) % W);
				tuli[y * W + x] = Math.max(0, tuli[alla] - ((Math.random() * 9) | 0) - 2);
			}
		}
	};
	// Tuli palaa jo, kun näkymä avautuu (liekit nousevat rivin kerrallaan).
	for (let i = 0; i < 90; i++) askel();
	let edellinen = -1;
	return (ctx, w, h, t) => {
		// Simulaatio noin 24 kertaa sekunnissa ruudunpäivityksestä riippumatta.
		if (t - edellinen > 1 / 24) {
			edellinen = t;
			askel();
			for (let i = 0; i < W * H; i++) {
				const [r, g, b] = vari(tuli[i]);
				kuva.data[i * 4] = r;
				kuva.data[i * 4 + 1] = g;
				kuva.data[i * 4 + 2] = b;
				kuva.data[i * 4 + 3] = 255;
			}
			pctx.putImageData(kuva, 0, 0);
		}
		ctx.fillStyle = '#050201';
		ctx.fillRect(0, 0, w, h);
		ctx.imageSmoothingEnabled = true;
		ctx.imageSmoothingQuality = 'high';
		// Tuli ruudun alaosaan; yläosa jää tummaksi takan seinäksi. Sumennus pehmentää pienen ruudukon liekeiksi
		// (selain ilman kankaan suodatinta piirtää saman karkeampana).
		ctx.filter = `blur(${Math.max(4, Math.round(w / 110))}px)`;
		ctx.drawImage(pieni, w * 0.1, h * 0.22, w * 0.8, h * 0.8);
		ctx.filter = 'none';
		const hehku = ctx.createRadialGradient(w / 2, h, h * 0.1, w / 2, h, h * 0.95);
		const syke = 0.2 + 0.05 * Math.sin(t * 3.1) + 0.03 * Math.sin(t * 7.3);
		hehku.addColorStop(0, `rgba(255,140,40,${syke})`);
		hehku.addColorStop(1, 'rgba(0,0,0,0)');
		ctx.fillStyle = hehku;
		ctx.fillRect(0, 0, w, h);
		const reuna = ctx.createRadialGradient(w / 2, h * 0.7, h * 0.3, w / 2, h * 0.7, h);
		reuna.addColorStop(0, 'rgba(0,0,0,0)');
		reuna.addColorStop(1, 'rgba(0,0,0,0.85)');
		ctx.fillStyle = reuna;
		ctx.fillRect(0, 0, w, h);
	};
}

function tahdet(n: number): { x: number; y: number; r: number; v: number }[] {
	return Array.from({ length: n }, () => ({ x: Math.random(), y: Math.random(), r: 0.4 + Math.random() * 1.2, v: Math.random() * 6.28 }));
}

/** Revontulet: tähtitaivas, tunturin siluetti ja hitaasti aaltoilevat verhot. */
function revontulet(): Piirto {
	const st = tahdet(140);
	const verhot = [
		{ y: 0.3, a: 0.09, f: 1.3, n: 0.11, vari: [70, 255, 150], k: 0.5 },
		{ y: 0.38, a: 0.07, f: 2.1, n: 0.07, vari: [60, 220, 190], k: 0.38 },
		{ y: 0.24, a: 0.06, f: 0.9, n: 0.05, vari: [150, 110, 255], k: 0.26 }
	];
	return (ctx, w, h, t) => {
		const taivas = ctx.createLinearGradient(0, 0, 0, h);
		taivas.addColorStop(0, '#02040c');
		taivas.addColorStop(1, '#0a1a2c');
		ctx.fillStyle = taivas;
		ctx.fillRect(0, 0, w, h);
		for (const s of st) {
			ctx.globalAlpha = 0.45 + 0.4 * Math.sin(t * 0.8 + s.v);
			ctx.fillStyle = '#dfe9ff';
			ctx.fillRect(s.x * w, s.y * h * 0.75, s.r, s.r);
		}
		ctx.globalAlpha = 1;
		ctx.globalCompositeOperation = 'lighter';
		const askel = Math.max(6, w / 160);
		for (const v of verhot) {
			for (let x = 0; x < w + askel; x += askel) {
				const p = x / w;
				const y = (v.y + v.a * Math.sin(p * 6.28 * v.f + t * v.n * 6.28) + 0.03 * Math.sin(p * 21 + t * 0.4)) * h;
				const korkeus = h * (0.24 + 0.1 * Math.sin(p * 9 + t * 0.23 + v.f));
				const voima = v.k * (0.55 + 0.45 * Math.sin(p * 13 + t * 0.31 + v.y * 10));
				const g = ctx.createLinearGradient(0, y - korkeus, 0, y);
				g.addColorStop(0, `rgba(${v.vari[0]},${v.vari[1]},${v.vari[2]},0)`);
				g.addColorStop(0.8, `rgba(${v.vari[0]},${v.vari[1]},${v.vari[2]},${voima * 0.35})`);
				g.addColorStop(1, `rgba(${v.vari[0]},${v.vari[1]},${v.vari[2]},0)`);
				ctx.fillStyle = g;
				ctx.fillRect(x, y - korkeus, askel + 1, korkeus);
			}
		}
		ctx.globalCompositeOperation = 'source-over';
		// Tunturit.
		ctx.fillStyle = '#03070d';
		ctx.beginPath();
		ctx.moveTo(0, h);
		for (let x = 0; x <= w; x += w / 60) {
			const p = x / w;
			ctx.lineTo(x, h * (0.8 - 0.07 * Math.sin(p * 3.1 + 0.4) - 0.04 * Math.sin(p * 7.7 + 1.3) - 0.015 * Math.sin(p * 23)));
		}
		ctx.lineTo(w, h);
		ctx.closePath();
		ctx.fill();
	};
}

/** Avaruus: hidas lento tähtien halki ja kaukainen sumu. */
function avaruus(): Piirto {
	const st = Array.from({ length: 260 }, () => ({ x: Math.random() * 2 - 1, y: Math.random() * 2 - 1, z: Math.random() }));
	let edellinen = 0;
	return (ctx, w, h, t) => {
		const dt = Math.min(0.1, t - edellinen);
		edellinen = t;
		ctx.fillStyle = '#01020a';
		ctx.fillRect(0, 0, w, h);
		const sumu = (x: number, y: number, r: number, c: string) => {
			const g = ctx.createRadialGradient(x, y, 0, x, y, r);
			g.addColorStop(0, c);
			g.addColorStop(1, 'rgba(0,0,0,0)');
			ctx.fillStyle = g;
			ctx.fillRect(0, 0, w, h);
		};
		sumu(w * (0.3 + 0.03 * Math.sin(t * 0.05)), h * 0.4, h * 0.8, 'rgba(60,40,140,0.28)');
		sumu(w * (0.72 + 0.02 * Math.cos(t * 0.04)), h * 0.62, h * 0.7, 'rgba(20,90,130,0.24)');
		for (const s of st) {
			s.z -= dt * 0.035;
			if (s.z <= 0.02) {
				s.x = Math.random() * 2 - 1;
				s.y = Math.random() * 2 - 1;
				s.z = 1;
			}
			const x = w / 2 + (s.x / s.z) * w * 0.5;
			const y = h / 2 + (s.y / s.z) * h * 0.5;
			if (x < 0 || x > w || y < 0 || y > h) continue;
			const koko = Math.max(0.6, (1 - s.z) * 2.6);
			ctx.globalAlpha = Math.min(1, (1 - s.z) * 1.4 + 0.15);
			ctx.fillStyle = '#eaf1ff';
			ctx.beginPath();
			ctx.arc(x, y, koko, 0, 6.28);
			ctx.fill();
		}
		ctx.globalAlpha = 1;
	};
}

/** Käynnistää teeman piirron kankaalle; palauttaa pysäytysfunktion. `sumu` ei piirrä mitään. */
export function piirra(canvas: HTMLCanvasElement, teema: Teema): () => void {
	const ctx = canvas.getContext('2d');
	if (!ctx || teema === 'sumu') return () => {};
	const piirto = teema === 'takka' ? takka() : teema === 'revontulet' ? revontulet() : avaruus();
	const rauha = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false;
	let raf = 0;
	let elossa = true;
	const alku = performance.now();
	const koko = () => {
		// Enintään 1280 px leveä piirtopinta: riittää pehmeälle taustalle ja säästää tehoa televisiossa.
		const k = Math.min(1, 1280 / Math.max(1, canvas.clientWidth));
		const w = Math.max(2, Math.round(canvas.clientWidth * k));
		const h = Math.max(2, Math.round(canvas.clientHeight * k));
		if (canvas.width !== w || canvas.height !== h) {
			canvas.width = w;
			canvas.height = h;
		}
	};
	const kierros = (nyt: number) => {
		if (!elossa) return;
		koko();
		piirto(ctx, canvas.width, canvas.height, (nyt - alku) / 1000);
		// Vähennetty liike: takka piirretään harvoin, muut pysyvät paikallaan ensimmäisen kuvan jälkeen.
		if (!rauha) raf = requestAnimationFrame(kierros);
		else if (teema === 'takka') window.setTimeout(() => (raf = requestAnimationFrame(kierros)), 500);
	};
	raf = requestAnimationFrame(kierros);
	return () => {
		elossa = false;
		cancelAnimationFrame(raf);
	};
}

// ------------------------------------------------------------------ ääni

function kohina(ac: AudioContext, sekuntia: number, ruskea: boolean): AudioBuffer {
	const b = ac.createBuffer(1, ac.sampleRate * sekuntia, ac.sampleRate);
	const d = b.getChannelData(0);
	let viime = 0;
	for (let i = 0; i < d.length; i++) {
		const v = Math.random() * 2 - 1;
		if (ruskea) {
			viime = (viime + 0.02 * v) / 1.02;
			d[i] = viime * 3.5;
		} else d[i] = v;
	}
	return b;
}

/**
 * Teeman ääni Web Audiolla: takan rätinä ja humina, tuuli revontulille, hidas sointu avaruudelle.
 * Palauttaa pysäytysfunktion (häivytys 0,6 s). Selain sallii äänen, koska katko avataan painalluksella;
 * jos ääntä ei sallita, funktio ei tee mitään.
 */
export function soita(teema: Teema): () => void {
	const AC = window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
	if (!AC) return () => {};
	let ac: AudioContext;
	try {
		ac = new AC();
	} catch {
		return () => {};
	}
	void ac.resume().catch(() => {});
	const ulos = ac.createGain();
	ulos.gain.value = 0;
	ulos.gain.linearRampToValueAtTime(teema === 'sumu' ? 0.16 : 0.22, ac.currentTime + 1.5);
	ulos.connect(ac.destination);
	const ajastimet: number[] = [];
	const lahde = (b: AudioBuffer) => {
		const s = ac.createBufferSource();
		s.buffer = b;
		s.loop = true;
		s.start();
		return s;
	};
	const sointu = (taajuudet: number[], taso: number) => {
		for (const f of taajuudet) {
			for (const viritys of [-4, 4]) {
				const o = ac.createOscillator();
				o.type = 'sine';
				o.frequency.value = f;
				o.detune.value = viritys;
				const g = ac.createGain();
				g.gain.value = taso / taajuudet.length;
				const lfo = ac.createOscillator();
				lfo.frequency.value = 0.03 + Math.random() * 0.05;
				const lg = ac.createGain();
				lg.gain.value = (taso / taajuudet.length) * 0.6;
				lfo.connect(lg).connect(g.gain);
				o.connect(g).connect(ulos);
				o.start();
				lfo.start();
			}
		}
	};
	if (teema === 'takka') {
		const humina = ac.createBiquadFilter();
		humina.type = 'lowpass';
		humina.frequency.value = 220;
		const hg = ac.createGain();
		hg.gain.value = 0.9;
		lahde(kohina(ac, 4, true)).connect(humina).connect(hg).connect(ulos);
		const valkoinen = kohina(ac, 1, false);
		const ratina = () => {
			if (ac.state === 'closed') return;
			const s = ac.createBufferSource();
			s.buffer = valkoinen;
			const f = ac.createBiquadFilter();
			f.type = 'bandpass';
			f.frequency.value = 1200 + Math.random() * 3800;
			f.Q.value = 1.5;
			const g = ac.createGain();
			const nyt = ac.currentTime;
			const voima = 0.15 + Math.random() * 0.5;
			g.gain.setValueAtTime(voima, nyt);
			g.gain.exponentialRampToValueAtTime(0.001, nyt + 0.03 + Math.random() * 0.07);
			s.connect(f).connect(g).connect(ulos);
			s.start(nyt, Math.random() * 0.8, 0.12);
			ajastimet.push(window.setTimeout(ratina, 40 + Math.random() * (Math.random() < 0.2 ? 900 : 260)));
		};
		ratina();
	} else if (teema === 'revontulet') {
		const f = ac.createBiquadFilter();
		f.type = 'bandpass';
		f.frequency.value = 420;
		f.Q.value = 0.6;
		const lfo = ac.createOscillator();
		lfo.frequency.value = 0.07;
		const lg = ac.createGain();
		lg.gain.value = 240;
		lfo.connect(lg).connect(f.frequency);
		lfo.start();
		const g = ac.createGain();
		g.gain.value = 1.1;
		lahde(kohina(ac, 4, true)).connect(f).connect(g).connect(ulos);
		sointu([146.83, 220, 293.66], 0.12);
	} else if (teema === 'avaruus') {
		sointu([65.41, 98, 130.81, 196], 0.5);
	} else {
		// Sumennettu lähetys: rauhallinen sointu, jotta hiljaisuus ei tunnu katkolta.
		sointu([110, 164.81, 220, 277.18], 0.4);
	}
	return () => {
		ajastimet.forEach((a) => window.clearTimeout(a));
		try {
			ulos.gain.cancelScheduledValues(ac.currentTime);
			ulos.gain.setTargetAtTime(0, ac.currentTime, 0.15);
		} catch {
			/* konteksti on jo suljettu */
		}
		window.setTimeout(() => void ac.close().catch(() => {}), 700);
	};
}

/** Lyhyt kaksisävelinen merkkiääni: ohjelma jatkuu, kun katsoja on toisessa välilehdessä. */
export function merkkiaani(): void {
	const AC = window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
	if (!AC) return;
	try {
		const ac = new AC();
		void ac.resume().catch(() => {});
		[660, 880].forEach((f, i) => {
			const o = ac.createOscillator();
			const g = ac.createGain();
			o.frequency.value = f;
			const alku = ac.currentTime + i * 0.22;
			g.gain.setValueAtTime(0, alku);
			g.gain.linearRampToValueAtTime(0.25, alku + 0.03);
			g.gain.exponentialRampToValueAtTime(0.001, alku + 0.4);
			o.connect(g).connect(ac.destination);
			o.start(alku);
			o.stop(alku + 0.45);
		});
		window.setTimeout(() => void ac.close().catch(() => {}), 1200);
	} catch {
		/* ääntä ei sallita: otsikko ja ilmoitus riittävät */
	}
}

/** Välilehtien välinen viesti: suora lähetys kertoo katkon ajaksi avatulle jaksolle, että ohjelma jatkuu. */
export const KATKOKANAVA = 'media-katko';
