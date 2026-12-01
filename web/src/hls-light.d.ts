// hls.js:n kevyt koostumus (ei DRM:ää, tekstityksiä eikä vaihtoehtoisia ääniraitoja,
// joita ydin ei käytä). Paketti ei toimita sille omia tyyppejä.
declare module 'hls.js/light' {
	import Hls from 'hls.js';
	export default Hls;
}
