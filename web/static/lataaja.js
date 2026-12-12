// Deplex 0.28.0 (Median 1.15.0:sta): matkalatausten taustasäie. Lataa videon paloina suoraan puhelimen muistiin (OPFS)
// synkronisella kahvalla: se kirjoittaa paikalleen ilman väliaikaista kopiota, joten keskeytynyt lataus jatkuu
// Range-pyynnöllä siitä mihin jäi. Videon jälkeen pienet liitteet (tekstitykset, juliste) kokonaisina.
// Viestit: { tyyppi: 'lataa', avain, url, nimi, koko, liitteet: [{ url, nimi }] } ja { tyyppi: 'pysayta' }.
'use strict';

let keskeytys = false;

self.onmessage = async (e) => {
	const m = e.data;
	if (m.tyyppi === 'pysayta') {
		keskeytys = true;
		return;
	}
	if (m.tyyppi !== 'lataa') return;
	keskeytys = false;
	try {
		await lataa(m);
	} catch (err) {
		postMessage({ tyyppi: 'virhe', avain: m.avain, viesti: String((err && err.message) || err) });
	}
};

async function kirjoita(juuri, nimi, data) {
	const fh = await juuri.getFileHandle(nimi, { create: true });
	const h = await fh.createSyncAccessHandle();
	try {
		h.truncate(0);
		let n = 0;
		while (n < data.byteLength) {
			const k = h.write(data.subarray(n), { at: n });
			if (!k) throw new Error('kirjoitus palautti 0 (tila loppu?)');
			n += k;
		}
		h.flush();
	} finally {
		h.close();
	}
}

async function liitteet(juuri, lista) {
	for (const l of lista || []) {
		const res = await fetch(l.url, { credentials: 'same-origin' });
		if (!res.ok) {
			if (l.valinnainen) continue;
			throw new Error(`${l.nimi}: HTTP ${res.status}`);
		}
		await kirjoita(juuri, l.nimi, new Uint8Array(await res.arrayBuffer()));
	}
}

async function lataa({ avain, url, nimi, koko, liitteet: lista }) {
	const juuri = await navigator.storage.getDirectory();
	const fh = await juuri.getFileHandle(nimi, { create: true });
	const h = await fh.createSyncAccessHandle();
	let suljettu = false;
	const sulje = () => {
		if (!suljettu) {
			suljettu = true;
			h.close();
		}
	};
	try {
		let pos = h.getSize();
		if (!(koko && pos >= koko)) {
			const res = await fetch(url, { headers: pos > 0 ? { Range: `bytes=${pos}-` } : {}, credentials: 'same-origin' });
			if (pos > 0 && res.status === 200) {
				h.truncate(0);
				pos = 0;
			} else if (!res.ok) {
				throw new Error('HTTP ' + res.status);
			}
			const lukija = res.body.getReader();
			const t0 = performance.now();
			const b0 = pos;
			let viimeFlush = pos;
			let viimeRaportti = 0;
			for (;;) {
				if (keskeytys) {
					await lukija.cancel();
					break;
				}
				const { done, value } = await lukija.read();
				if (done) break;
				let kirjoitettu = 0;
				while (kirjoitettu < value.byteLength) {
					const n = h.write(value.subarray(kirjoitettu), { at: pos + kirjoitettu });
					if (!n) throw new Error('kirjoitus palautti 0 (tila loppu?)');
					kirjoitettu += n;
				}
				pos += value.byteLength;
				if (pos - viimeFlush > 32 * 1024 * 1024) {
					h.flush();
					viimeFlush = pos;
				}
				const nyt = performance.now();
				if (nyt - viimeRaportti > 500) {
					viimeRaportti = nyt;
					postMessage({ tyyppi: 'edistys', avain, pos, nopeus: (pos - b0) / Math.max(0.001, (nyt - t0) / 1000) });
				}
			}
			h.flush();
		}
		const lopussa = h.getSize();
		sulje();
		if (keskeytys) {
			postMessage({ tyyppi: 'pysaytetty', avain, pos: lopussa });
			return;
		}
		if (koko && lopussa !== koko) throw new Error(`koko ${lopussa} / ${koko}`);
		await liitteet(juuri, lista);
		postMessage({ tyyppi: 'valmis', avain, pos: lopussa });
	} finally {
		try {
			sulje();
		} catch {}
	}
}
