// Profiilikuvan valmistelu selaimessa: kuvan suunta (EXIF) huomioidaan, keskeltä rajataan neliö
// ja pienennetään. Uusi JPEG ei sisällä alkuperäisen kuvan metatietoja (esim. sijaintia).
// Palvelin tarkistaa ja koodaa kuvan silti itse uudelleen.

export class AvatarError extends Error {
	constructor(public reason: 'small' | 'unreadable') {
		super(reason);
	}
}

export async function squareJpeg(file: Blob, size = 512): Promise<Blob> {
	let bmp: ImageBitmap;
	try {
		bmp = await createImageBitmap(file, { imageOrientation: 'from-image' });
	} catch {
		throw new AvatarError('unreadable');
	}
	try {
		const side = Math.min(bmp.width, bmp.height);
		if (side < 64) throw new AvatarError('small');
		const out = Math.min(size, side);
		const canvas = document.createElement('canvas');
		canvas.width = out;
		canvas.height = out;
		const ctx = canvas.getContext('2d');
		if (!ctx) throw new AvatarError('unreadable');
		// Läpinäkyvät kohdat valkoista taustaa vasten, kuten palvelimella.
		ctx.fillStyle = '#ffffff';
		ctx.fillRect(0, 0, out, out);
		ctx.imageSmoothingQuality = 'high';
		ctx.drawImage(bmp, (bmp.width - side) / 2, (bmp.height - side) / 2, side, side, 0, 0, out, out);
		return await new Promise<Blob>((resolve, reject) =>
			canvas.toBlob((b) => (b ? resolve(b) : reject(new AvatarError('unreadable'))), 'image/jpeg', 0.9)
		);
	} finally {
		bmp.close();
	}
}
