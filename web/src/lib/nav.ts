import { goto } from '$app/navigation';

/**
 * beta.43.2 (B3): "takaisin" sovelluksen sisällä. `history.back()` vie ulos sovelluksesta, jos sivu avattiin
 * ulkoisesta linkistä (Matrix-ilmoitus, jaettu osoite) eikä sovelluksessa ole vielä siirrytty mihinkään.
 * Juuriasettelu merkitsee ensimmäisen sovelluksen sisäisen siirtymän; sitä ennen palataan aina varasivulle.
 */
let sisainen = false;

export function merkitseSisainen(): void {
	sisainen = true;
}

export function takaisin(vara: string): void {
	if (sisainen && history.length > 1) history.back();
	else void goto(vara, { replaceState: true });
}
