// beta.63: kanavalogon seuranta suoran lähetyksen soittimessa (ks. lib/logo.ts). Näyte otetaan videon
// kahdesta yläkulmasta pienelle kankaalle; malli opitaan ohjelman aikana ja tallennetaan kanavakohtaisesti
// tälle laitteelle, joten seuraavalla kerralla tunnistus on käytössä heti.

import { KORKEUS, LEVEYS, Logomalli, RAJA, reunat } from '$lib/logo';

const AVAIN = 'media.logo.';
const KANAVIA_ENINTAAN = 12;
/** Peräkkäisiä osumia (1 s välein) ennen kuin ohjelman katsotaan jatkuvan. */
const PERAKKAIN = 3;

export class Logovahti {
	private mallit: [Logomalli, Logomalli];
	private kangas: HTMLCanvasElement;
	private ctx: CanvasRenderingContext2D | null;
	private kulma: number | null = null;
	private putki = 0;
	private putkenAlku = 0;
	private opittu = 0;
	/** Kuvan luku ei onnistu (selain estää tai video ei ole valmis): tunnistus ei ole käytössä. */
	estetty = false;

	constructor(private kanava: string) {
		this.kangas = document.createElement('canvas');
		this.kangas.width = LEVEYS;
		this.kangas.height = KORKEUS;
		this.ctx = this.kangas.getContext('2d', { willReadFrequently: true });
		let a: string | null = null;
		let b: string | null = null;
		try {
			const t = JSON.parse(localStorage.getItem(AVAIN + kanava) ?? 'null') as { m?: string[] } | null;
			a = t?.m?.[0] ?? null;
			b = t?.m?.[1] ?? null;
		} catch {
			/* ei tallennettua mallia */
		}
		this.mallit = [Logomalli.tuo(a), Logomalli.tuo(b)];
	}

	/** Reunakuvat vasemmasta ja oikeasta yläkulmasta (30 % × 22 % kuvasta); `null` = näytettä ei saatu. */
	private nayte(video: HTMLVideoElement): [Float32Array, Float32Array] | null {
		const w = video.videoWidth;
		const h = video.videoHeight;
		if (!this.ctx || !w || !h || video.readyState < 2) return null;
		const out: Float32Array[] = [];
		try {
			for (const x of [0, 0.7]) {
				this.ctx.imageSmoothingQuality = 'high';
				this.ctx.drawImage(video, x * w, 0, 0.3 * w, 0.22 * h, 0, 0, LEVEYS, KORKEUS);
				const d = this.ctx.getImageData(0, 0, LEVEYS, KORKEUS).data;
				const g = new Uint8Array(LEVEYS * KORKEUS);
				for (let i = 0; i < g.length; i++) g[i] = (d[i * 4] * 77 + d[i * 4 + 1] * 150 + d[i * 4 + 2] * 29) >> 8;
				out.push(reunat(g));
			}
		} catch {
			this.estetty = true;
			return null;
		}
		return [out[0], out[1]];
	}

	/** Ohjelman aikana, 2 s välein. */
	opi(video: HTMLVideoElement): void {
		const n = this.nayte(video);
		if (!n) return;
		this.mallit[0].opi(n[0]);
		this.mallit[1].opi(n[1]);
		if (++this.opittu % 30 === 0) this.tallenna();
	}

	valmis(): boolean {
		return !this.estetty && this.mallit.some((m) => m.valmis());
	}

	/**
	 * beta.66: näkyykö kanavan logo juuri nyt (ohjelman aikana, 1 s välein). `null` = ei voida sanoa
	 * (malli kesken tai näytettä ei saatu). Ei muuta tilaa: kulma valitaan mallin vahvuuden mukaan.
	 */
	nakyy(video: HTMLVideoElement): boolean | null {
		if (!this.valmis()) return null;
		const q = this.mallit.map((m) => m.laatu());
		const paras = Math.max(...q);
		if (paras <= 0) return null;
		const n = this.nayte(video);
		if (!n) return null;
		const i = q.indexOf(paras);
		return this.mallit[i].osuma(n[i]) >= RAJA;
	}

	/** Katkon alussa: valitaan kulma, jossa logo on. */
	aloitaKatko(): void {
		const q = this.mallit.map((m) => m.laatu());
		this.kulma = Math.max(...q) > 0 ? q.indexOf(Math.max(...q)) : null;
		this.putki = 0;
		this.tallenna();
	}

	/**
	 * Katkon aikana, 1 s välein. Palauttaa videon ajan (s), josta ohjelma jatkui, kun logo on näkynyt
	 * kolmessa peräkkäisessä näytteessä; muuten `null`.
	 */
	tarkista(video: HTMLVideoElement): number | null {
		if (this.kulma === null) return null;
		const n = this.nayte(video);
		if (!n) return null;
		if (this.mallit[this.kulma].osuma(n[this.kulma]) >= RAJA) {
			if (this.putki === 0) this.putkenAlku = video.currentTime;
			if (++this.putki >= PERAKKAIN) return this.putkenAlku;
		} else this.putki = 0;
		return null;
	}

	tallenna(): void {
		if (!this.mallit.some((m) => m.n > 0)) return;
		try {
			localStorage.setItem(AVAIN + this.kanava, JSON.stringify({ t: Date.now(), m: this.mallit.map((m) => m.vie()) }));
			// Vanhimmat kanavat pois, jotta tallennustila ei täyty.
			const avaimet = Object.keys(localStorage).filter((k) => k.startsWith(AVAIN));
			if (avaimet.length > KANAVIA_ENINTAAN) {
				avaimet
					.map((k) => ({ k, t: (JSON.parse(localStorage.getItem(k) ?? '{}') as { t?: number }).t ?? 0 }))
					.sort((x, y) => x.t - y.t)
					.slice(0, avaimet.length - KANAVIA_ENINTAAN)
					.forEach((x) => localStorage.removeItem(x.k));
			}
		} catch {
			/* tallennus ei onnistu: malli opitaan uudelleen seuraavalla kerralla */
		}
	}
}
