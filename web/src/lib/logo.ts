// beta.63 (päätös 11.11.2026): kanavalogon tunnistus selaimessa mainoskatkon lopun havaitsemiseen.
//
// Kanavan logo on kuvan yläkulmassa ohjelman aikana ja poissa mainoskatkon aikana. Malli oppii logon itse:
// kulmasta lasketaan reunakuva, ja pikselit, joissa reuna pysyy samana kuvasta toiseen, ovat logoa (muu kuva
// vaihtuu). Katkon aikana jokaista kuvaa verrataan malliin; kun logo palaa, ohjelma jatkuu.
//
// Mitattu 11.11.2026 kolmella tallenteella (MTV3, TV5, Liv): mainosten aikana suurin osuma 0,31, ohjelman
// jatkuessa 0,75–0,99, paluu havaittu 3–5 s katkon lopusta (prototyyppi `logo_proto2.py`, sama laskenta).
// Kuvasuhteen mustan palkin reuna ja grafiikan kehykset (viivat) jätetään pois, koska mainoksissa on samoja.

export const LEVEYS = 144;
export const KORKEUS = 60;
const N = LEVEYS * KORKEUS;
/** Näytteitä ennen kuin malli on käyttökelpoinen (2 s välein = 2 min). */
export const KYPSA = 60;
const A0 = 1 / 45;
const A1 = 1 / 90;
/** Opetus jatkuu valmiilla mallilla vain kuvista, joissa logo näkyy (mainokset eivät pilaa mallia). */
const PORTTI = 0.5;
/** Osuma, jonka ylittävä kuva tulkitaan logoksi katkon aikana. */
export const RAJA = 0.6;
const NOLLAUS = 300;
const MASKI_MIN = 25;

/** Harmaasävykuva (LEVEYS × KORKEUS) → reunakuva: vaaka- ja pystyeron summa, enintään 255. */
export function reunat(g: ArrayLike<number>): Float32Array {
	const e = new Float32Array(N);
	for (let y = 1; y < KORKEUS - 1; y++) {
		for (let x = 1; x < LEVEYS - 1; x++) {
			const i = y * LEVEYS + x;
			const v = Math.abs(g[i + 1] - g[i - 1]) + Math.abs(g[i + LEVEYS] - g[i - LEVEYS]);
			e[i] = v > 255 ? 255 : v;
		}
	}
	return e;
}

type Maski = { m: Uint8Array; maara: number; vr: Uint8Array; vs: Uint8Array; y0: number; y1: number; x0: number; x1: number; laatu: number };

export class Logomalli {
	n = 0;
	ohi = 0;
	ka = new Float32Array(N);
	pois = new Float32Array(N);
	private tila: Maski | null = null;

	nollaa(): void {
		this.n = 0;
		this.ohi = 0;
		this.ka.fill(0);
		this.pois.fill(0);
		this.tila = null;
	}

	private maski(): Maski {
		if (this.tila) return this.tila;
		const v = new Float32Array(N);
		for (let i = 0; i < N; i++) v[i] = this.ka[i] - 0.6 * this.pois[i];
		const jarj = Float32Array.from(v).sort();
		const raja = Math.max(14, jarj[Math.min(N - 1, Math.floor(N * 0.97))]);
		// Viivat: rivi tai sarake, jolla vakaa reuna jatkuu yli 40 % matkasta; naapurit mukaan. Raja suhteessa
		// logon rajaan, jotta yksityiskohtainen kuva (paljon heikkoja reunoja) ei näytä pelkiltä viivoilta.
		const viivaRaja = Math.max(10, raja * 0.5);
		const vr0 = new Uint8Array(KORKEUS);
		const vs0 = new Uint8Array(LEVEYS);
		const sarake = new Uint16Array(LEVEYS);
		for (let y = 0; y < KORKEUS; y++) {
			let c = 0;
			for (let x = 0; x < LEVEYS; x++) {
				if (v[y * LEVEYS + x] > viivaRaja) {
					c++;
					sarake[x]++;
				}
			}
			if (c > LEVEYS * 0.4) vr0[y] = 1;
		}
		for (let x = 0; x < LEVEYS; x++) if (sarake[x] > KORKEUS * 0.4) vs0[x] = 1;
		const vr = new Uint8Array(KORKEUS);
		const vs = new Uint8Array(LEVEYS);
		for (let y = 0; y < KORKEUS; y++) vr[y] = vr0[y] || vr0[y - 1] || vr0[y + 1] ? 1 : 0;
		for (let x = 0; x < LEVEYS; x++) vs[x] = vs0[x] || vs0[x - 1] || vs0[x + 1] ? 1 : 0;
		const m = new Uint8Array(N);
		let maara = 0;
		let y0 = KORKEUS;
		let y1 = -1;
		let x0 = LEVEYS;
		let x1 = -1;
		let summa = 0;
		for (let y = 0; y < KORKEUS; y++) {
			if (vr[y]) continue;
			for (let x = 0; x < LEVEYS; x++) {
				const i = y * LEVEYS + x;
				// >=: terävä logo mustalla palkilla voi olla tasan ylärajassa (255) koko alaltaan.
				if (vs[x] || !(v[i] >= raja)) continue;
				m[i] = 1;
				maara++;
				summa += v[i];
				if (y < y0) y0 = y;
				if (y > y1) y1 = y;
				if (x < x0) x0 = x;
				if (x > x1) x1 = x;
			}
		}
		this.tila = {
			m, maara, vr, vs,
			y0: Math.max(0, y0 - 3), y1: Math.min(KORKEUS, y1 + 4), x0: Math.max(0, x0 - 3), x1: Math.min(LEVEYS, x1 + 4),
			laatu: maara ? summa / maara : 0
		};
		return this.tila;
	}

	valmis(): boolean {
		return this.n >= KYPSA && this.maski().maara >= MASKI_MIN;
	}

	/** Mallin vahvuus kulman valintaan (vakaan reunan keskiarvo logon kohdalla); 0 = ei valmis. */
	laatu(): number {
		return this.valmis() ? this.maski().laatu : 0;
	}

	/** Kuvan ja mallin korrelaatio logon ympäristössä (−1…1); viivat pois. 0 = ei mallia. */
	osuma(e: Float32Array): number {
		const t = this.maski();
		if (t.maara < MASKI_MIN) return 0;
		let sa = 0;
		let sb = 0;
		let k = 0;
		for (let y = t.y0; y < t.y1; y++) {
			if (t.vr[y]) continue;
			for (let x = t.x0; x < t.x1; x++) {
				if (t.vs[x]) continue;
				const i = y * LEVEYS + x;
				sa += this.ka[i];
				sb += e[i];
				k++;
			}
		}
		if (!k) return 0;
		const ma = sa / k;
		const mb = sb / k;
		let ab = 0;
		let aa = 0;
		let bb = 0;
		for (let y = t.y0; y < t.y1; y++) {
			if (t.vr[y]) continue;
			for (let x = t.x0; x < t.x1; x++) {
				if (t.vs[x]) continue;
				const i = y * LEVEYS + x;
				const a = this.ka[i] - ma;
				const b = e[i] - mb;
				ab += a * b;
				aa += a * a;
				bb += b * b;
			}
		}
		const d = Math.sqrt(aa * bb);
		return d > 0 ? ab / d : 0;
	}

	private paivita(e: Float32Array, a: number): void {
		for (let i = 0; i < N; i++) {
			this.pois[i] += a * (Math.abs(e[i] - this.ka[i]) - this.pois[i]);
			this.ka[i] += a * (e[i] - this.ka[i]);
		}
		this.tila = null;
	}

	/** Opetus ohjelman aikana. Valmis malli päivittyy vain kuvista, joissa logo näkyy. */
	opi(e: Float32Array): void {
		if (!this.valmis()) {
			this.n++;
			this.paivita(e, Math.max(A0, 1 / this.n));
			// Vakaata logoa ei löytynyt pitkään aikaan (kulmassa ei ole logoa): aloitetaan alusta.
			if (this.n > KYPSA * 6 && !this.valmis()) this.nollaa();
			return;
		}
		if (this.osuma(e) >= PORTTI) {
			this.ohi = 0;
			this.n++;
			this.paivita(e, A1);
		} else if (++this.ohi > NOLLAUS) this.nollaa();
	}

	/** Tallennusmuoto (noin 23 kt): näytemäärä ja kaksi taulukkoa tavuina. */
	vie(): string {
		const t = new Uint8Array(N * 2);
		for (let i = 0; i < N; i++) {
			t[i] = Math.max(0, Math.min(255, Math.round(this.ka[i])));
			t[N + i] = Math.max(0, Math.min(255, Math.round(this.pois[i])));
		}
		let s = '';
		for (let i = 0; i < t.length; i += 4096) s += String.fromCharCode(...t.subarray(i, i + 4096));
		return `${Math.min(this.n, 100000)}:${btoa(s)}`;
	}

	static tuo(s: string | null | undefined): Logomalli {
		const malli = new Logomalli();
		try {
			const [n, data] = (s ?? '').split(':');
			const raaka = atob(data ?? '');
			if (raaka.length !== N * 2) return malli;
			for (let i = 0; i < N; i++) {
				malli.ka[i] = raaka.charCodeAt(i);
				malli.pois[i] = raaka.charCodeAt(N + i);
			}
			malli.n = Math.max(0, Math.min(100000, Number(n) | 0));
		} catch {
			malli.nollaa();
		}
		return malli;
	}
}
