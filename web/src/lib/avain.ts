// beta.58 (päätös 10.11.2026, valinta B): profiilin avaus pääsyavaimella (Face ID, Touch ID, sormenjälki).
// Ydin antaa haasteen (`/api/session/profile/avain` tai `/api/profiles/{id}/avaimet/alku`), selain allekirjoittaa
// laitteen biometrialla, ja ydin tarkistaa allekirjoituksen. PIN-koodi jää varalle.
//
// Safari vaatii, että `navigator.credentials` kutsutaan suoraan painalluksesta. Siksi haaste haetaan valmiiksi
// (`valmistele*`), ja painallus kutsuu vain `create`/`get`-funktiota ilman välissä odotettavaa verkkopyyntöä.

import { del, get, post } from '$lib/api';

export function b64u(buf: ArrayBuffer | Uint8Array): string {
	const b = buf instanceof Uint8Array ? buf : new Uint8Array(buf);
	let s = '';
	for (const x of b) s += String.fromCharCode(x);
	return btoa(s).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

export function pura(s: string): Uint8Array<ArrayBuffer> {
	const b = atob(s.replace(/-/g, '+').replace(/_/g, '/') + '==='.slice((s.length + 3) % 4));
	const out = new Uint8Array(new ArrayBuffer(b.length));
	for (let i = 0; i < b.length; i++) out[i] = b.charCodeAt(i);
	return out;
}

/** Tukeeko selain pääsyavaimia (ja onko sivu suojatussa yhteydessä). */
export function tuettu(): boolean {
	return typeof window !== 'undefined' && window.isSecureContext && typeof window.PublicKeyCredential === 'function';
}

/** Haaste, joka vanhenee ytimessä 120 s:ssa; käytetään enintään 100 s. */
const IKA_MS = 100_000;

type Kuvaus = { id: string; type: 'public-key' };

export type Avaus = { haaste: string; haettu: number; options: PublicKeyCredentialRequestOptions };
export type Lisays = { haaste: string; haettu: number; options: PublicKeyCredentialCreationOptions };

export type Vahvistus = {
	haaste: string;
	credentialId: string;
	clientDataJson: string;
	authenticatorData: string;
	signature: string;
};

export function tuore(v: { haettu: number } | null | undefined): boolean {
	return !!v && Date.now() - v.haettu < IKA_MS;
}

/** Profiilin avauksen haaste etukäteen (profiilivalinta, PIN-ikkuna). */
export async function valmisteleAvaus(profileId: string): Promise<Avaus> {
	const r = await post<{ haaste: string; publicKey: { challenge: string; rpId: string; allowCredentials: Kuvaus[]; userVerification: UserVerificationRequirement; timeout: number } }>(
		'/api/session/profile/avain',
		{ profileId }
	);
	return {
		haaste: r.haaste,
		haettu: Date.now(),
		options: {
			challenge: pura(r.publicKey.challenge),
			rpId: r.publicKey.rpId,
			allowCredentials: r.publicKey.allowCredentials.map((c) => ({ type: 'public-key', id: pura(c.id) })),
			userVerification: r.publicKey.userVerification,
			timeout: r.publicKey.timeout
		}
	};
}

/** Painalluksesta: laitteen biometria → vahvistus ytimelle (`avain`-kenttä). null = käyttäjä perui. */
export async function avaa(a: Avaus): Promise<Vahvistus | null> {
	let c: Credential | null;
	try {
		c = await navigator.credentials.get({ publicKey: a.options });
	} catch (e) {
		if (e instanceof DOMException && (e.name === 'NotAllowedError' || e.name === 'AbortError')) return null;
		throw e;
	}
	if (!c || !(c instanceof PublicKeyCredential)) return null;
	const r = c.response as AuthenticatorAssertionResponse;
	return {
		haaste: a.haaste,
		credentialId: b64u(c.rawId),
		clientDataJson: b64u(r.clientDataJSON),
		authenticatorData: b64u(r.authenticatorData),
		signature: b64u(r.signature)
	};
}

/** Avaimen lisäyksen haaste etukäteen (vaatii tuoreen PIN-koodin). */
export async function valmisteleLisays(profileId: string): Promise<Lisays> {
	type Vastaus = {
		haaste: string;
		publicKey: {
			rp: PublicKeyCredentialRpEntity;
			user: { id: string; name: string; displayName: string };
			challenge: string;
			pubKeyCredParams: PublicKeyCredentialParameters[];
			timeout: number;
			attestation: AttestationConveyancePreference;
			authenticatorSelection: AuthenticatorSelectionCriteria;
			excludeCredentials: Kuvaus[];
		};
	};
	const r = await post<Vastaus>(`/api/profiles/${profileId}/avaimet/alku`, {});
	const p = r.publicKey;
	return {
		haaste: r.haaste,
		haettu: Date.now(),
		options: {
			rp: p.rp,
			user: { id: pura(p.user.id), name: p.user.name, displayName: p.user.displayName },
			challenge: pura(p.challenge),
			pubKeyCredParams: p.pubKeyCredParams,
			timeout: p.timeout,
			attestation: p.attestation,
			authenticatorSelection: p.authenticatorSelection,
			excludeCredentials: p.excludeCredentials.map((c) => ({ type: 'public-key', id: pura(c.id) }))
		}
	};
}

/** Laitteen nimi avainlistaan (käyttäjä näkee, millä laitteella avain on). */
export function laitteenNimi(): string {
	const ua = navigator.userAgent;
	if (/iPhone/.test(ua)) return 'iPhone';
	if (/iPad/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1)) return 'iPad';
	if (/Macintosh/.test(ua)) return 'Mac';
	if (/Android/.test(ua)) return 'Android';
	if (/Windows/.test(ua)) return 'Windows';
	if (/Linux/.test(ua)) return 'Linux';
	return 'Pääsyavain';
}

/** Painalluksesta: luo avain laitteelle ja tallenna se profiiliin. null = käyttäjä perui. */
export async function lisaa(profileId: string, l: Lisays): Promise<{ id: string; nimi: string } | null> {
	let c: Credential | null;
	try {
		c = await navigator.credentials.create({ publicKey: l.options });
	} catch (e) {
		if (e instanceof DOMException && (e.name === 'NotAllowedError' || e.name === 'AbortError')) return null;
		throw e;
	}
	if (!c || !(c instanceof PublicKeyCredential)) return null;
	const r = c.response as AuthenticatorAttestationResponse;
	const spki = r.getPublicKey?.();
	if (!spki) throw new Error('getPublicKey puuttuu');
	return post<{ id: string; nimi: string }>(`/api/profiles/${profileId}/avaimet`, {
		haaste: l.haaste,
		credentialId: b64u(c.rawId),
		clientDataJson: b64u(r.clientDataJSON),
		authenticatorData: b64u(r.getAuthenticatorData()),
		publicKey: b64u(spki),
		alg: r.getPublicKeyAlgorithm(),
		nimi: laitteenNimi()
	});
}

export type AvainTieto = { id: string; nimi: string; luotu: string | null; kaytetty: string | null };

export async function lista(profileId: string): Promise<AvainTieto[]> {
	return (await get<{ avaimet: AvainTieto[] }>(`/api/profiles/${profileId}/avaimet`)).avaimet;
}

export async function poista(profileId: string, id: string): Promise<void> {
	await del(`/api/profiles/${profileId}/avaimet/${id}`);
}
