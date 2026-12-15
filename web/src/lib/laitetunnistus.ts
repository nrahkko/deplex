// 0.27.0: ladattavien sovellusten ehdotus (Asetukset → Tämä laite → Sovellukset), kuten Media 1.16.0:ssa.
// Tunnistaa laitteen ja käyttöjärjestelmän selaimen tiedoista ja ehdottaa sopivinta julkaisun tiedostoa. Jos laitteelle
// ei ole sovellusta tai tunnistus on epävarma, ehdotusta ei anneta: kaikki sovellukset löytyvät julkaisusivulta.

export type Laite =
	| 'mac-arm'
	| 'mac-intel'
	| 'mac'
	| 'windows'
	| 'linux'
	| 'linux-arm'
	| 'android'
	| 'android-tv'
	| 'samsung-tv'
	| 'sailfish'
	| 'ios'
	| 'tuntematon';

export type Tiedosto = { nimi: string; osoite: string; selite?: 'deb' | 'appimage' | 'arm64' | 'x64' | 'armv7hl' };

const REPO = 'https://github.com/nrahkko/deplex';

/** Julkaisusivu, jolla ovat kaikki tämän version sovellukset (tai uusin, jos versio ei ole tiedossa). */
export function julkaisusivu(versio: string | null | undefined): string {
	return versio && /^\d+\.\d+\.\d+([.-][0-9A-Za-z.-]+)?$/.test(versio) ? `${REPO}/releases/tag/v${versio}` : `${REPO}/releases/latest`;
}

/** Tunnistus pelkästä selaintunnisteesta ja kosketuspisteistä (testattava ilman selainta). */
export function tunnistaUa(ua: string, kosketus = 0, arkkitehtuuri: string | null = null): Laite {
	if (/Tizen/i.test(ua)) return 'samsung-tv';
	if (/Sailfish/i.test(ua)) return 'sailfish';
	if (/Android/i.test(ua)) {
		return /\bTV\b|Android TV|GoogleTV|AFT[A-Z]|BRAVIA|SHIELD Android TV|CrKey|SMART-TV|Large Screen/i.test(ua) ? 'android-tv' : 'android';
	}
	if (/iPhone|iPad|iPod/.test(ua) || (/Macintosh/.test(ua) && kosketus > 1)) return 'ios';
	if (/SMART-TV|Web0S|NetCast|HbbTV/i.test(ua)) return 'tuntematon';
	if (/Windows NT/.test(ua)) return /ARM/i.test(arkkitehtuuri ?? '') ? 'tuntematon' : 'windows';
	if (/Macintosh|Mac OS X/.test(ua)) {
		if (arkkitehtuuri === 'arm') return 'mac-arm';
		if (arkkitehtuuri === 'x86') return 'mac-intel';
		return 'mac';
	}
	// 0.40.0: 64-bittinen ARM-Linux saa oman sovelluksen; 32-bittiselle (armv7) ei ole sovellusta.
	if (/Linux|X11/.test(ua) && !/CrOS/.test(ua)) {
		if (/armv[67]/i.test(ua)) return 'tuntematon';
		return /aarch64|arm64/i.test(ua) || arkkitehtuuri === 'arm' ? 'linux-arm' : 'linux';
	}
	return 'tuntematon';
}

/** Macin suoritinarkkitehtuuri: Chromium kertoo sen suoraan; Safarissa ja Firefoxissa näytönohjaimen nimestä. */
async function macArkkitehtuuri(): Promise<string | null> {
	try {
		const uad = (navigator as Navigator & { userAgentData?: { getHighEntropyValues(k: string[]): Promise<{ architecture?: string }> } }).userAgentData;
		if (uad) {
			const v = await uad.getHighEntropyValues(['architecture']);
			if (v.architecture === 'arm' || v.architecture === 'x86') return v.architecture;
		}
	} catch {
		/* ei tietoa */
	}
	try {
		const gl = document.createElement('canvas').getContext('webgl');
		const tiedot = gl?.getExtension('WEBGL_debug_renderer_info');
		const nimi = tiedot && gl ? String(gl.getParameter(tiedot.UNMASKED_RENDERER_WEBGL)) : '';
		if (/Apple (M\d|GPU)/i.test(nimi)) return 'arm';
		if (/Intel|AMD|Radeon|NVIDIA/i.test(nimi)) return 'x86';
	} catch {
		/* ei tietoa */
	}
	return null;
}

export async function tunnista(): Promise<Laite> {
	if (typeof navigator === 'undefined') return 'tuntematon';
	const ua = navigator.userAgent;
	let arkkitehtuuri: string | null = null;
	if (/Macintosh/.test(ua) && navigator.maxTouchPoints <= 1) arkkitehtuuri = await macArkkitehtuuri();
	else if (/Windows NT|Linux/.test(ua)) {
		try {
			const uad = (navigator as Navigator & { userAgentData?: { getHighEntropyValues(k: string[]): Promise<{ architecture?: string }> } }).userAgentData;
			arkkitehtuuri = uad ? ((await uad.getHighEntropyValues(['architecture'])).architecture ?? null) : null;
		} catch {
			arkkitehtuuri = null;
		}
	}
	return tunnistaUa(ua, navigator.maxTouchPoints ?? 0, arkkitehtuuri);
}

/** Ehdotetut tiedostot laitteelle; tyhjä = ei sovellusta tälle laitteelle (tai versio ei tiedossa). */
export function ehdotus(laite: Laite, versio: string | null | undefined): Tiedosto[] {
	if (!versio || !/^\d+\.\d+\.\d+$/.test(versio)) return [];
	const t = (nimi: string, selite?: Tiedosto['selite']): Tiedosto => ({ nimi, osoite: `${REPO}/releases/download/v${versio}/${nimi}`, selite });
	switch (laite) {
		case 'mac-arm':
			return [t(`deplex-desktop-${versio}-macos-arm64.dmg`, 'arm64')];
		case 'mac-intel':
			return [t(`deplex-desktop-${versio}-macos-x64.dmg`, 'x64')];
		case 'mac':
			return [t(`deplex-desktop-${versio}-macos-arm64.dmg`, 'arm64'), t(`deplex-desktop-${versio}-macos-x64.dmg`, 'x64')];
		case 'windows':
			return [t(`deplex-desktop-${versio}-windows-x64-setup.exe`)];
		case 'linux':
			return [t(`deplex-desktop-${versio}-amd64.deb`, 'deb'), t(`deplex-desktop-${versio}-x86_64.AppImage`, 'appimage')];
		case 'linux-arm':
			return [t(`deplex-desktop-${versio}-arm64.deb`, 'deb'), t(`deplex-desktop-${versio}-aarch64.AppImage`, 'appimage')];
		case 'android':
			return [t(`deplex-mobile-${versio}.apk`)];
		case 'android-tv':
			return [t(`deplex-tv-${versio}.apk`)];
		case 'samsung-tv':
			return [t(`deplex-tv-samsung-${versio}.wgt`)];
		case 'sailfish':
			return [t(`harbour-deplex-${versio}.aarch64.rpm`, 'arm64'), t(`harbour-deplex-${versio}.armv7hl.rpm`, 'armv7hl')];
		default:
			return [];
	}
}
