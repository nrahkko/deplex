export type ProfileKind = 'owner' | 'adult' | 'child';
export type Rating = 'S' | '7' | '12' | '16' | '18';
export type Theme =
	| 'yo'
	| 'kaamos'
	| 'ruska'
	| 'valo'
	| 'oma'
	// beta.47: kuvateemat (Deplexin demojulisteiden paletit ja tunturimaisema)
	| 'pitkayo'
	| 'porotie'
	| 'lasisatama'
	| 'juhannus'
	| 'kupari'
	| 'revontulet'
	| 'yojuna'
	| 'tundra';

/** beta.45: profiilin ulkoasu. Korostus ja pohja koskevat Oma-teemaa, koko ja tiheys kaikkia teemoja. */
export interface Appearance {
	accent: string;
	base: 'dark' | 'light' | 'system';
	textSize: 'normal' | 'large' | 'larger';
	density: 'comfortable' | 'compact';
	/** 0.37.0: ulkoasu (skin), ks. ulkoasu.svelte.ts. */
	skin?: string;
}
export type SubtitleSize = 's' | 'm' | 'l' | 'xl';

export interface Profile {
	id: string;
	name: string;
	kind: ProfileKind;
	avatarColor: string;
	/** Oma kuva (osoite versioineen) tai null, jolloin näytetään nimikirjaimet. */
	avatar?: string | null;
	pinLockedUntil: string | null;
	maxRating: Rating | null;
	allowedLibraries: string[];
	theme: Theme;
	/** beta.45: vain omalla profiililla (`/api/me`). */
	appearance?: Appearance;
	subtitleSize: SubtitleSize;
	/** Suora TV: null = profiilityypin oletus (lapsille pois, muille päällä). */
	liveTv: boolean | null;
	/** beta.44: lapsiprofiilin pelirivit (yes / no / age). Vain lapsille. */
	games?: GamesMode;
	hasPin?: boolean;
	/** beta.58: profiilin voi avata pääsyavaimella (Face ID, sormenjälki) tässä selaimessa. */
	hasPasskey?: boolean;
	locked?: boolean;
}

export interface EngineStatus {
	ready: boolean;
	version: string | null;
	error: string | null;
}

export interface Me {
	account: { name: string; isAdmin: boolean; authKind?: 'oidc' | 'local'; email?: string | null };
	csrf: string;
	/** `selain` tai `laite` (televisio, beta.10). */
	kind?: 'selain' | 'laite';
	profile: Profile | null;
	ownerHasPin: boolean;
	/** 0.38.0: tekoäly (merkityshaku): asennettu palvelimelle, profiilin oma valinta, käytössä tälle profiilille. */
	ai?: { installed: boolean; profileOn?: boolean; search?: boolean };
	/** 0.39.0: kielimalli (lisätieto, vinkit). `info`/`tips` = käytettävissä tälle profiilille; `consent` = pilvipalvelu hyväksytty (tai paikallinen). */
	aiChat?: {
		available: boolean;
		cloud?: boolean;
		host?: string;
		consent?: boolean;
		info?: boolean;
		tips?: boolean;
		serverInfo?: boolean;
		serverTips?: boolean;
		ownInfo?: boolean;
		ownTips?: boolean;
	};
	/** 0.37.0: ylläpidon pakottama ulkoasu ja asennetut ulkoasupaketit. */
	skins?: { forced: string | null; custom: import('./ulkoasu.svelte').UlkoasuManifest[] };
	ownerId: string | null;
	authFresh: boolean;
	reauthFresh: boolean;
	pinFresh: boolean;
	engine: EngineStatus;
	/** 1.10: Kuvat (Immich): käytössä palvelimella, tilillä avain, näkyykö tälle profiilille. */
	kuvat?: { kaytossa: boolean; avain?: boolean; nakyy?: boolean };
}

export interface Images {
	poster: string | null;
	posterHash: string | null;
	still: string | null;
	backdrop: string | null;
	backdropHash: string | null;
	thumb: string | null;
	logo: string | null;
	aspect: number | null;
}

export interface UserData {
	played: boolean;
	progress: number | null;
	positionTicks: number;
	unplayed: number | null;
	favorite: boolean;
}

export type ItemType =
	| 'movie'
	| 'series'
	| 'season'
	| 'episode'
	| 'collection'
	| 'video'
	| 'album'
	| 'artist'
	| 'track'
	| 'folder'
	| 'other';

/** Esittäjä tai albumiesittäjä. Tunniste puuttuu, jos Jellyfin tuntee vain nimen. */
export interface Ref {
	id: string | null;
	name: string;
}

export interface Item {
	id: string;
	type: ItemType;
	name: string;
	year: number | null;
	officialRating: string | null;
	communityRating: number | null;
	runtimeTicks: number | null;
	premiereDate: string | null;
	endDate: string | null;
	status: string | null;
	overview: string | null;
	genres: string[] | null;
	tagline: string | null;
	seriesId: string | null;
	seriesName: string | null;
	seasonId: string | null;
	seasonNumber: number | null;
	indexNumber: number | null;
	childCount: number | null;
	images: Images;
	userData: UserData | null;
	/** Musiikki: Audio kappaleille. */
	mediaType?: string | null;
	album?: string | null;
	albumId?: string | null;
	albumArtist?: string | null;
	albumArtists?: Ref[] | null;
	artists?: Ref[] | null;
	container?: string | null;
	/** 1.3: Uutta sinulle -rivin kortti (elokuva, uusi sarja tai sarjaan tulleet jaksot). */
	uutuus?: { laji: 'elokuva' | 'sarja' | 'jaksot'; maara?: number } | null;
}

export interface AlbumDetail extends Item {
	totalTicks: number;
	discs: number;
}

export interface Person {
	/** 1.2: henkilösivun tunniste (puuttuu TMDb:stä tulleilta tallenteiden tekijöiltä). */
	id?: string | null;
	name: string;
	role: string | null;
	type: string;
	image: string | null;
}

/** 1.2: henkilösivu. */
export interface PersonDetail {
	id: string;
	name: string;
	image: string | null;
	born: number | null;
	died: number | null;
	birthplace: string | null;
	overview: string | null;
	items: (Item & { tehtavat: string[]; rooli: string | null })[];
}

/** 1.2: haun henkilö. */
export interface PersonHit {
	id: string;
	name: string;
	image: string | null;
}

/** 1.2: kokoelma (TMDb-kokoelma). */
export interface CollectionCard {
	id: string;
	name: string | null;
	poster: string | null;
	count: number;
	years: string | null;
}

export interface CollectionDetail extends CollectionCard {
	overview: string | null;
	backdrop: string | null;
	items: Item[];
}

/** 1.2: kirjaston suodattimien vaihtoehdot. */
export interface FilterOptions {
	years: number[];
	decades: number[];
	ratings: string[];
	genres: string[];
	studios: { id: string; name: string }[];
}

export interface MediaInfo {
	container: string | null;
	size: number | null;
	bitrate: number | null;
	video: { codec: string; width: number; height: number; range: string | null; title: string | null } | null;
	/** 0.26.0: `index` = Jellyfinin raitaindeksi (kohdesivun valikot välittävät sen toistolle). */
	audio: { index?: number | null; language: string | null; title: string | null; codec: string; channels: number | null; kind?: AudioKind }[];
	subtitles: { index?: number | null; language: string | null; title: string | null; forced: boolean | null; name?: string | null; format?: string | null; hearingImpaired?: boolean | null }[];
}

/** beta.15: saman elokuvan versio (sama TMDb-tunniste). Paras profiilille ensin. */
export interface Version {
	id: string;
	current: boolean;
	/** ISO 639-2 (kansion kieli, jos puhuttu versio; muuten oletusääniraita). */
	language: string | null;
	dub: boolean;
	quality: '4K' | '1080p' | '720p' | 'SD' | null;
	hdr: boolean;
	part: number | null;
	sample: boolean;
	/** Tiedostonimi, jos versio ei muuten erotu toisesta. */
	hint: string | null;
}

export interface ItemDetail extends Item {
	originalTitle: string | null;
	studios: string[] | null;
	countries: string[] | null;
	people: Person[] | null;
	media: MediaInfo | null;
	similar: Item[];
	versions?: Version[];
	/** beta.17: saman TMDb-kokoelman muut elokuvat (jatko-osat) julkaisuvuoden mukaan. */
	collection?: Item[];
	/** beta.61: TV-tallenteen tunnistus (vain tallenteilla). */
	tallenne?: { tila: 'auto' | 'kasin' | 'ei_loytynyt' | 'ei'; laji?: 'movie' | 'tv'; tmdbId: number | null; alkuperainen: string; voiKorjata: boolean };
	/** 1.1: kirjaston elokuvan tai sarjan tunnistuksen korjaus (aikuisen profiili; lapselle ei kenttää). */
	tunnistus?: { voiKorjata: boolean; viimeisin: TunnistusKorjaus | null };
	/** 1.4: profiilin oma arvio (-1 peukku alas, 1 peukku ylös, 2 rakastin); kenttä vain elokuvilla ja sarjoilla. */
	omaArvio?: Arvo | null;
}

/** 1.4: oma arvio. */
export type Arvo = -1 | 1 | 2;

/** 1.4: profiilin yksityisyys (Asetukset → Yksityisyys; lapsiprofiilille pääprofiilin profiilieditorissa). */
export interface Yksityisyys {
	keruuPois: boolean;
	nollattu: string | null;
	muokattavissa: boolean;
	lapsi: boolean;
	maarat: { tilastot: number; arviot: number; katselukohdat: number | null };
	poisto: { kaynnissa: boolean; tehty: number; yhteensa: number; virheita: number; valmis: string | null } | null;
}

/** 1.1: viimeisin tunnistuksen korjaus tai sen peruminen. */
export interface TunnistusKorjaus {
	id: string;
	tila: 'kaynnissa' | 'valmis' | 'epaonnistui';
	peruminen: boolean;
	peruttu: boolean;
	vanhaNimi: string;
	vanhaVuosi: number | null;
	uusiNimi: string | null;
	uusiVuosi: number | null;
	tekija: string;
	aika: string;
	voiPerua: boolean;
}

export interface HomeResponse {
	hero: Item | null;
	/** beta.15: karuselli, enintään 10 uusinta elokuvaa. */
	heroes?: Item[];
	rows: HomeRow[];
	/** beta.43: profiililla on oma rivimääritys (muuten oletusjärjestys). */
	custom?: boolean;
	/** beta.43.1: määrityksen rivit, jotka jäivät pois (tyhjä tai virhe), jotta asetukset voivat kertoa syyn. */
	hidden?: { row: EtusivuRivi; reason: 'empty' | 'error' }[];
}

export interface Library {
	id: string;
	name: string;
	type: 'movies' | 'tvshows' | 'music' | 'homevideos';
	image: string | null;
	/** 1.9: Radiopajan kirjasto (avautuu Radiopaja-sivulle). */
	radio?: boolean;
}

export interface HomeRow {
	id: string;
	/** beta.43: services ja livetv ovat selaimen rivejä ilman kohteita; genre, random ja unplayed uusia sisältörivejä. */
	kind: 'resume' | 'nextup' | 'latest' | 'favorites' | 'services' | 'genre' | 'random' | 'unplayed' | 'livetv' | 'games' | 'uutuudet' | 'sinulle' | 'koska' | 'kuvat';
	/** 1.10 kuvat: rivin kuvat ovat päivän muistoja (muuten uusimmat). Kohteet ovat `KuvaRiviKohde`-muotoisia. */
	memories?: boolean;
	title?: string;
	/** 1.4 koska: mihin rivi perustuu (tykätty tai katsottu elokuva tai sarja). */
	seed?: { id: string; name: string; type: 'movie' | 'series'; syy: 'tykkasit' | 'katsoit' };
	libraryId?: string;
	libraryType?: string;
	genre?: string;
	type?: EtusivuTyyppi;
	/** livetv: profiilin valitsemat kanavat (selain hakee ne `/api/livetv/channels`-rajapinnasta). */
	channels?: string[];
	/** beta.44 games: lista ja RomM:n etusivu (Näytä kaikki). Kohteet ovat `GameItem`-muotoisia. */
	list?: GameList;
	moreUrl?: string;
	items: Item[];
}

/** beta.44: pelivirta (RomM). */
export type GameList = 'latest' | 'favorites';
export type GamesMode = 'yes' | 'no' | 'age';

export interface GameItem {
	id: string;
	name: string;
	platform: string;
	/** Kansikuva ytimen kautta (`/pelikuva/{id}`) tai null. */
	image: string | null;
	/** Peli RomM:ssä (avautuu uuteen välilehteen). */
	url: string;
}

export type EtusivuTyyppi = 'movie' | 'series';

/** beta.43: etusivun rivi profiilin määrityksessä (sama muoto kuin ytimen `etusivu::Rivi`). */
export type EtusivuRivi =
	| { kind: 'resume' }
	| { kind: 'nextup' }
	| { kind: 'favorites' }
	| { kind: 'services' }
	| { kind: 'uutuudet' }
	| { kind: 'sinulle' }
	| { kind: 'koska' }
	| { kind: 'latest'; library: string }
	| { kind: 'genre'; genre: string; type: EtusivuTyyppi }
	| { kind: 'random'; type: EtusivuTyyppi }
	| { kind: 'unplayed'; type: EtusivuTyyppi }
	| { kind: 'livetv'; channels: string[] }
	| { kind: 'games'; list: GameList }
	| { kind: 'kuvat' };

export interface EtusivuResponse {
	custom: boolean;
	rows: EtusivuRivi[];
	options: {
		libraries: { id: string; name: string; type: string }[];
		liveTv: boolean;
		/** beta.44: pelirivit käytettävissä tälle profiilille (RomM käytössä, ei televisio, lapsen tila ≠ no). */
		games?: boolean;
		/** 1.10: kuvarivi käytettävissä (tilillä Immich-avain, profiilille kuvia). */
		photos?: boolean;
		maxRows: number;
		maxChannels: number;
	};
}

/** beta.43.3: ääniraidan laji (raidan otsikosta): tavallinen, kuvailutulkkaus (näkövammaisille) tai kommenttiraita. */
export type AudioKind = 'main' | 'descriptive' | 'commentary';

export interface Track {
	index: number;
	language: string | null;
	title: string | null;
	isDefault: boolean | null;
	codec?: string;
	channels?: number | null;
}

export interface AudioTrack extends Track {
	kind?: AudioKind;
}

export interface SubtitleTrack extends Track {
	isForced: boolean | null;
	kind: 'text' | 'burn';
	url: string | null;
	/** 0.17.0: raidan oma nimi ("Signs"), muoto ("ass", "srt"), erillinen tiedosto, kuulovammaisille. */
	name?: string | null;
	format?: string | null;
	isExternal?: boolean | null;
	isHearingImpaired?: boolean | null;
	/** 0.17.0: ASS/SSA alkuperäisenä selaimen piirrolle (JASSUB); `url` on WebVTT-varaversio. */
	assUrl?: string | null;
}

/** beta.49: aikajanan esikatselukuvat (`GET /api/items/{id}/trickplay`). `url` sisältää paikan `{arkki}`. */
export interface Esikatselu {
	width: number;
	height: number;
	columns: number;
	rows: number;
	count: number;
	intervalMs: number;
	url: string;
}

export interface PlaybackStart {
	kind: 'direct' | 'hls' | 'progressive';
	url: string;
	playMethod: 'DirectPlay' | 'DirectStream' | 'Transcode';
	playSessionId: string;
	mediaSourceId: string;
	container: string | null;
	durationTicks: number | null;
	startTicks: number;
	audioTracks: AudioTrack[];
	subtitles: SubtitleTrack[];
	/** 0.17.0: tiedoston upotetut fontit ASS-piirrolle. */
	fonts?: string[];
	defaultAudioIndex: number | null;
	defaultSubtitleIndex: number | null;
	/** 0.42.3: valittu (tai profiilin asetuksen mukainen) tekstitys mpv:n raitanumerona työpöytäsovellukselle. */
	mpvTekstitys?: number | 'no' | null;
	/** beta.43.3: tiedoston kaikki ääniraidat ovat kuvailutulkattuja (tai kommenttiraitoja). */
	onlyDescriptive?: boolean;
	/** beta.43.4: ääni ei ole millään profiilin kielistä (oletus suomi, englanti). */
	audioNotice?: { language: string | null; wanted: string[] } | null;
	transcodeReasons: string[] | null;
	/** beta.14: käytetty laatu. Puuttuu vanhemmalta ytimeltä. */
	quality?: { setting: 'auto' | 'original' | '1080p' | '720p' | '480p'; applied: 'original' | '1080p' | '720p' | '480p'; remote: boolean; maxBitrate: number; lower?: string | null };
}

export interface ModuleStatus {
	id: string;
	label: string;
	url: string;
	/** kaikki = kaikki profiilit; paaprofiili = vain tilin omistaja; 0.36.0: aikuiset, valitut */
	visibility: 'kaikki' | 'paaprofiili' | 'aikuiset' | 'valitut';
	available: boolean;
	/** Toimii vain kotiverkossa ja meshissä (26.10.2026: pelit). */
	homeOnly?: boolean;
	/** Kodin ulkopuolella näytettävä viesti; tyhjä = käyttöliittymän oletus. */
	awayMessage?: string | null;
	/** Pääseekö tämän selaimen käyttäjä palveluun (ydin päättää osoitteesta). */
	reachable?: boolean;
	/** Liitännäisen tyyppi (`tyyppi=`), määrää kuvakkeen. */
	kind?: string;
	/** 0.36.0: ylläpidon linkkikortin kuvake, korostusväri (#rrggbb) ja alarivi. */
	icon?: string | null;
	color?: string | null;
	description?: string | null;
	editable?: boolean;
}

// ------------------------------------------------------------------ suora TV

export interface Program {
	id: string;
	channelId: string;
	name: string;
	episodeTitle: string | null;
	start: string;
	end: string;
	overview: string | null;
	seasonNumber: number | null;
	episodeNumber: number | null;
	year: number | null;
	officialRating: string | null;
	isMovie: boolean;
	isSports: boolean;
	isNews: boolean;
	isKids: boolean;
	isSeries: boolean;
	isLive: boolean;
	isPremiere: boolean;
	timerId: string | null;
	seriesTimerId: string | null;
	channelName?: string | null;
	/** beta.35: oman kanavan ohjelma (iptv-org-opas). */
	own?: boolean;
	/** 1.11.0: oman kanavan ohjelman voi tallentaa (kanava on tallennettava ja katsoja saa hallita tallennuksia). */
	recordable?: boolean;
}

export interface Channel {
	id: string;
	name: string;
	number: string | null;
	image: string | null;
	/** beta.24: muut kanavat (numerot 100 alkaen), näytetään omana ryhmänään. */
	other?: boolean;
	/** beta.66: mainoskatkon näkymä alkaa itsestään, kun kanavan logo on ollut poissa näin monta sekuntia. */
	autoBreak?: number;
	/** beta.27: oma kanava (tilin pääprofiilin lisäämä), numerot 500–699. */
	own?: boolean;
	/** beta.31: yksityinen oma kanava (näkyy vain yksityisellä PIN-koodilla avattuna). */
	private?: boolean;
	/** beta.37: toisen tilin jakama kanava (numerot 700–799) ja omistajan nimi. */
	shared?: boolean;
	owner?: string | null;
	/** beta.37: omistajan näkymässä: kanava on jaettu kaikille tällä numerolla. */
	sharedByMe?: boolean;
	sharedNumber?: string | null;
	/** beta.32: oman kanavan toistokoe epäonnistui (syy `problem`). */
	works?: boolean;
	problem?: string | null;
	now?: Program | null;
	upcoming?: Program[];
}

/** beta.31: yksityisten kanavien tila kanavalistassa. */
export interface PrivateChannels {
	/** Tilillä on yksityinen PIN: näytetään avaus tai lukitus. */
	available: boolean;
	unlocked: boolean;
	until: string | null;
}

export interface LiveStatus {
	enabled: boolean;
	canManage: boolean;
}

export interface Guide {
	start: string;
	end: string;
	/** beta.15: luokkasuodatin (movie / sports). */
	kind?: 'movie' | 'sports' | null;
	serverTime: string;
	channels: Channel[];
	programs: Program[];
}

export interface Timer {
	id: string;
	programId: string | null;
	seriesTimerId: string | null;
	name: string;
	channelId: string;
	channelName: string | null;
	start: string;
	end: string;
	status: string | null;
	episodeTitle: string | null;
}

export interface SeriesTimer {
	id: string;
	name: string;
	channelId: string | null;
	channelName: string | null;
}

export interface Recording extends Item {
	channelName: string | null;
	recordedAt: string | null;
	inProgress: boolean;
}

export interface LivePlay {
	kind: 'hls';
	mode: 'passthrough' | 'jellyfin';
	url: string;
	channelId: string;
	playSessionId?: string;
	mediaSourceId?: string;
	liveStreamId?: string | null;
	/** Nettilähetys ei vastannut: kanava tulee varakanavalta (antenni). */
	fallback?: boolean;
	sourceChannelId?: string;
	/** beta.64: antennikanavan kuvaan piirretty tekstitys. `available` = kanavalla on valinta, `on` = päällä nyt,
	 * `failed` = tekstitystä pyydettiin, mutta tekstitetty lähetys ei auennut. */
	subtitles?: { available: boolean; on: boolean; failed?: boolean };
}

// ------------------------------------------------------------------ televisio (cast)

export interface CastSessionInfo {
	id: string;
	mine: boolean;
	profileName: string;
	itemId: string;
	kind: 'vod' | 'live';
	title: string;
	subtitle: string | null;
	playerState: 'PLAYING' | 'PAUSED' | 'BUFFERING' | 'IDLE' | string;
	position: number;
	duration: number | null;
	startedAt: string | null;
	/** 1.7: Media TV:n kaukosäädin: toiston raidat ja valinnat (tyhjä, jos televisio ei osaa ohjausta). */
	audioTracks?: CastTrack[];
	subtitles?: CastTrack[];
	audioIndex?: number | null;
	subtitleIndex?: number | null;
}

export interface CastTrack {
	index: number;
	language: string | null;
	title: string | null;
	/** Tekstitys: `text` tai `burn`; ääni: `descriptive`, `commentary` tai null. */
	kind: string | null;
}

export interface CastDeviceStatus {
	id: string;
	name: string;
	reachable: boolean;
	app: { id: string; name: string | null; status: string | null; ours: boolean } | null;
	volume: number | null;
	muted: boolean | null;
	session: CastSessionInfo | null;
	error: string | null;
	/** beta.23: `mediatv` = Media TV -sovellus (etätoisto); puuttuu Chromecasteilta. */
	kind?: 'mediatv';
	/** Kaukosäätimen toiminnot, jos rajattu (Media TV vaihe 1: vain lopetus). */
	controls?: string[];
}

/** Liitetty laite (televisio), beta.10. */
export interface Device {
	id: string;
	name: string;
	createdAt: string;
	lastSeenAt: string;
	expiresAt: string;
	/** beta.52: kioskitila (vain suora TV), sen profiili ja kioskitelevision vierasistunto. */
	kioski?: boolean;
	kioskiProfiili?: string | null;
	vieras?: boolean;
	tvVersio?: number | null;
	kioskiMahdollinen?: boolean;
	/** beta.55: tilit, jotka saavat toistaa tähän televisioon kysymättä ("Salli aina"). */
	luvat?: { accountId: string; name: string }[];
}

/** beta.52: pääkäyttäjän Liitetyt laitteet (kaikki tilit). */
export interface LiitettyLaite extends Device {
	accountId: string;
	account: string | null;
}

// ------------------------------------------------------------------ vikailmoitukset (beta.12)

export type BugStatus = 'uusi' | 'tutkitaan' | 'korjattu' | 'ei_korjata';

export interface BugReportRow {
	id: string;
	createdAt: string;
	accountName: string;
	profileName: string | null;
	clientKind: 'selain' | 'laite';
	message: string;
	page: string | null;
	itemId: string | null;
	appVersion: string;
	userAgent: string | null;
	context: Record<string, unknown>;
	status: BugStatus;
	note: string | null;
	handledAt: string | null;
	/** Valmis valinta (beta.13); vanhoissa ilmoituksissa null. Idealla aihe (0.10.0). */
	category: string | null;
	/** 0.10.0: vika tai kehitysidea. */
	kind: 'vika' | 'idea';
	/** 0.10.0: ylläpitäjä avasi välityksen kehittäjille. */
	forwardedAt: string | null;
}

export interface BugReportList {
	reports: BugReportRow[];
	counts: Record<BugStatus, number>;
	/** 0.10.0: avoimet lajeittain. */
	open: { vika: number; idea: number };
	/** 0.10.0: uudet (käsittelemättömät) lajeittain. */
	new: { vika: number; idea: number };
	/** 0.10.0: onko välitys kehittäjille käytössä (DEPLEX_FEEDBACK_REPO). */
	feedback: boolean;
	limit: number;
}

/** beta.18: YouTube-traileri (Jellyfin tai Seerr). */
export interface Trailer {
	youtubeId: string;
	name: string;
}

/** 1.5: lisämateriaalin laji (kirjasto: Jellyfinin ExtraType; YouTube: TMDb:n videotyyppi). */
export type LisaLaji =
	| 'kulissit'
	| 'poistettu'
	| 'featurette'
	| 'haastattelu'
	| 'kohtaus'
	| 'lyhyt'
	| 'traileri'
	| 'klippi'
	| 'muu'
	| 'mokat'
	| 'teaser'
	| 'alkutekstit';

/** 1.5: kirjaston lisämateriaali (toistetaan Median soittimessa); sarjassa `kausi` = kauden numero. */
export interface KirjastoLisa extends Item {
	laji: LisaLaji;
	kausi: number | null;
}

/** 1.5: TMDb:n video YouTubessa; pikkukuva ytimen kautta. */
export interface YoutubeLisa {
	youtubeId: string;
	name: string;
	laji: LisaLaji;
	kuva: string;
}

export interface Lisamateriaalit {
	kirjasto: KirjastoLisa[];
	youtube: YoutubeLisa[];
}

/** 1.5: kohtaus soittimessa: luku (nimi tai rooli) tai automaattinen viiden minuutin välein. */
export interface Kohtaus {
	alku: number;
	nimi: string | null;
	rooli: 'alkutunnus' | 'lopputekstit' | 'kertaus' | null;
}

export interface Kohtaukset {
	laji: 'luvut' | 'automaattinen' | null;
	kohtaukset: Kohtaus[];
}

/** beta.18: toivottava elokuva tai sarja Seerrin hausta. */
export interface Wish {
	type: 'movie' | 'series';
	tmdbId: number;
	title: string;
	originalTitle: string | null;
	year: number | null;
	overview: string | null;
	poster: string | null;
	status: 'none' | 'requested' | 'partial' | 'available' | 'blocked';
	itemId: string | null;
}

/** beta.19: toive Mediassa (omat toiveet, ilmoitukset ja ylläpito). */
export type WishStatus = 'odottaa' | 'hyvaksytty' | 'hylatty' | 'kirjastossa' | 'ei_loytynyt';

export interface WishRow {
	id: string;
	/** 1.8: `music` = kappaletoive Radiopajaan (ei TMDb-tunnistetta; `itemId` on albumi). */
	type: 'movie' | 'series' | 'music';
	tmdbId?: number;
	title: string;
	year: number | null;
	poster: string | null;
	status: WishStatus;
	reason: string | null;
	itemId: string | null;
	createdAt: string;
	decidedAt: string | null;
	availableAt: string | null;
}

/** 1.8: kappaletoive Radiopajaan. Tilat: radiossa, kirjastossa, hylatty, ei_loytynyt. */
export interface SongWishRow {
	id: string;
	type: 'music';
	title: string;
	artist: string;
	song: string;
	status: 'radiossa' | 'kirjastossa' | 'hylatty' | 'ei_loytynyt';
	/** Nettihaun lupa (ylläpitäjä). */
	lupa: boolean;
	/** Radiopajan tilateksti, esim. "Odottaa radiosta". */
	phase: string | null;
	reason: string | null;
	itemId: string | null;
	createdAt: string;
	decidedAt: string | null;
	availableAt: string | null;
	profileName?: string;
	accountName?: string;
	decidedBy?: string | null;
}

export interface AdminWishRow extends WishRow {
	profileName: string;
	accountName: string;
	decidedBy: string | null;
	seerrUser: number;
	seerrUrl: string | null;
}

export interface AdminWishList {
	wishes: AdminWishRow[];
	counts: Partial<Record<WishStatus, number>>;
	enabled: boolean;
}

// beta.22: tilastot (ylläpitäjän pääprofiili).
export interface StatsTop {
	otsikko: string;
	laji: string;
	itemId: string | null;
	kerrat: number;
	sekunnit?: number;
	profiilit: string[];
	viimeksi?: string | null;
}

export interface Stats {
	jakso: string;
	yhteenveto: { kerrat: number; sekunnit: number; kohteita: number; profiileja: number; musiikki: number };
	katsotuimmat: StatsTop[];
	profiilit: { profiili: string; tili: string; kerrat: number; sekunnit: number; musiikki: number; viimeksi: string | null }[];
	laitteet: { laite: string; laji: string; kerrat: number; sekunnit: number; kotona: number; ulkona: number; viimeksi: string | null }[];
	aikajana: {
		aika: string;
		profiili: string;
		tili: string;
		laji: string;
		otsikko: string;
		tarkenne: string | null;
		itemId: string | null;
		laite: string;
		laiteLaji: string;
		koti: boolean;
		ip: string | null;
		sekunnit: number;
		nyt: boolean;
	}[];
	tallennus: { alkaen: string | null; ipPaivaa: number; tapahtumiaKk: number; kertaSekuntia: number };
}

export interface StatsHistory {
	profiilit: { profiili: string; tili: string; elokuvia: number; jaksoja: number; viimeksi: string | null; viimeisin: string | null }[];
	katsotuimmat: StatsTop[];
}

/** beta.69: Live-tilanne (`GET /api/admin/live`). Vain määriä: ei sitä, kuka katsoo tai mitä. */
export interface LiveNayte {
	/** Unix-aika (s). */
	t: number;
	/** Käynnissä olevat toistot (ei tauolla olevia). */
	toistot: number;
	tauolla: number;
	/** Toistoista ne, jotka palvelin muuntaa. */
	muunnokset: number;
	/** Eri tilit, joilla toimintaa viiden minuutin sisällä. */
	kayttajat: number;
	/** Eri laitteet (kirjautumiset) viiden minuutin sisällä. */
	laitteet: number;
	kotiKbps: number;
	ulosKbps: number;
}

export interface LiveNyt {
	nyt: LiveNayte;
	/** Viimeinen tunti 10 s välein. */
	naytteet: LiveNayte[];
	valiS: number;
	tanaan: {
		kotiTavut: number;
		ulosTavut: number;
		toistoS: number;
		kayttajat: number;
		huippuToistot: number;
		huippuToistotAika: string | null;
	};
}

export interface LiveRivi {
	t: number;
	toistot: number;
	tauolla: number;
	muunnokset: number;
	kayttajat: number;
	laitteet: number;
	kotiTavut: number;
	ulosTavut: number;
	huippuKbps: number;
	toistoS: number;
	minuutteja: number;
	/** Vain päiväriveillä (30 vrk, 12 kk): eri käyttäjiä päivän aikana. */
	paivanKayttajat?: number;
}

export type LiveJakso = '24h' | '7d' | '30d' | '12kk';

export interface LiveHistoria {
	jakso: LiveJakso;
	valiS: number;
	paivittain: boolean;
	rivit: LiveRivi[];
	yhteenveto: {
		kotiTavut: number;
		ulosTavut: number;
		toistoS: number;
		huippuKayttajat: number;
		huippuLaitteet: number;
		minuutteja: number;
		huippuToistot: number;
		huippuToistotAika: string | null;
		huippuKbps: number;
		huippuKbpsAika: string | null;
		paivanKayttajat: number;
	};
	tunneittain: { tunti: number; keskiarvo: number; enintaan: number }[];
}

/** 1.3: uutuusilmoitukset (Asetukset → Ilmoitukset; puhelinsovellus näyttää ilmoitukset itse). */
export interface UutuusAsetukset {
	elokuvat: boolean;
	sarjat: boolean;
	jaksot: 'seuratut' | 'kaikki' | 'ei';
	musiikki: boolean;
	pelit: boolean;
	hiljaaAlku: number;
	hiljaaLoppu: number;
}

export interface UutuusLaite {
	id: string;
	nimi: string;
	lisatty: string | null;
	tarkistettu: string | null;
	tama: boolean;
}

export interface UutuusVastaus {
	asetukset: UutuusAsetukset;
	valikoima: { musiikki: boolean; pelit: boolean };
	laitteet: UutuusLaite[];
	/** null = selain; puhelinsovelluksessa tilattu tähän puhelimeen tai ei. */
	tamaLaite: boolean | null;
	hiljaistaNyt: boolean;
	/** Puhelimen tarkistusväli sekunteina. */
	tarkistus: number;
}

/** 1.6: sarjan puuttuva jakso (Sonarr: esitetty, seurannassa, ei kirjastossa). */
export interface PuuttuvaJakso {
	kausi: number;
	jakso: number;
	nimi: string;
	esitetty: string | null;
	tila: 'puuttuu' | 'ladataan';
}

export interface PuuttuvatJaksot {
	tuettu: boolean;
	puuttuvat: PuuttuvaJakso[];
	tulossa: number;
	seuraava?: string | null;
	voiPyytaa?: boolean;
	pyydetty?: string | null;
}

/** 1.9: Radiopajan kanava- tai podcast-lisäys (omat ja ylläpito). */
export interface RadioSourceRow {
	id: string;
	kind: 'kanava' | 'podcast';
	name: string;
	url: string;
	host: string;
	status: 'odottaa' | 'lisatty' | 'hylatty' | 'virhe';
	reason: string | null;
	radioId: number | null;
	createdAt: string;
	decidedAt: string | null;
	profileName?: string;
	accountName?: string;
	decidedBy?: string | null;
}

/** 1.10: Kuvat (Immich). Kuva tai video; `pvm` UTC-aikaleima, `siirto` paikallisen ajan erotus tunteina. */
export interface Kuva {
	id: string;
	video: boolean;
	pvm: string | null;
	siirto?: number | null;
	paikallinen?: string | null;
	suhde: number;
	kesto: number | null;
	suosikki: boolean;
	vuottaSitten?: number;
}

export interface KuvaRiviKohde {
	id: string;
	image: string;
	video: boolean;
	date: string | null;
	ratio: number;
	yearsAgo: number | null;
}

export interface KuvaAlbumi {
	id: string;
	nimi: string;
	kuvaus: string;
	maara: number;
	kansi: string | null;
	alku: string | null;
	loppu: string | null;
	jaettu: boolean;
}

export interface KuvaHenkilo {
	id: string;
	nimi: string;
	suosikki: boolean;
}

export interface KuvaMuisto {
	id: string;
	vuosi: number;
	vuottaSitten: number;
	kuvat: Kuva[];
}

export interface KuvatTila {
	kaytossa: boolean;
	avain?: boolean;
	omistaja?: boolean;
	nakyy?: boolean;
	nimi?: string | null;
	immichUrl?: string;
	oikeudet?: string[];
}

/** 0.41.0: `GET /api/admin/live/toistotavat` — käynnissä olevien toistojen tapa ja syyt, ilman katsojaa tai kohdetta. */
export interface ToistotapaRivi {
	tapa: string;
	tauolla: boolean;
	laji: string | null;
	laite: string | null;
	lahde: {
		sailio: string | null;
		video: { koodekki: string | null; profiili: string | null; bittisyvyys: number | null; leveys: number | null; korkeus: number | null; alue: string | null } | null;
		aani: { koodekki: string | null; kanavat: number | null } | null;
		bittinopeus: number | null;
	};
	muunnos: {
		sailio: string | null;
		video: string | null;
		aani: string | null;
		kuvaSellaisenaan: boolean | null;
		aaniSellaisenaan: boolean | null;
		bittinopeus: number | null;
		laitteisto: string | null;
		syyt: string[] | null;
		eteneminen: number | null;
	} | null;
}
