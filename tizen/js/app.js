/* Media kevyt (Tizen 4.0+, Chromium 56). Tarkoituksella ES5: ei moduuleja, ei async/await, ei ?. eikä ??.
   Rajapinta: sama laiterajapinta kuin Android TV -sovelluksella (pariliitos, Authorization: Bearer). */
(function () {
  'use strict';

  var VERSIO = '0.4.0';
  var LAHDE = window.MEDIA_KEVYT_LAHDE || 'paketti';
  var KAYNNISTETTY = Date.now();
  var BASE = typeof window.MEDIA_BASE === 'string' ? window.MEDIA_BASE : '';
  var KOE = window.MEDIA_KOE || null;
  var TICKS = 10000000;
  var CAPS = { hevc: false, av1: false, vp9: false, mkv: false, webm: false, ac3: false, eac3: false, opus: false, flac: false, hlsNative: true };
  /** Toiston kyvyt. Kokeiluasetukset (0.3.0): alkuperäinen ääni (AC-3/E-AC-3) ja kuva (HEVC) ilman muunnosta.
      `varma` = pelkkä perusjoukko (suora TV ja paluu, kun kokeilu ei toistunut). */
  function kyvyt(varma) {
    var c = {}, k;
    for (k in CAPS) c[k] = CAPS[k];
    if (!varma && muisti('alkupaani') === '1') { c.ac3 = true; c.eac3 = true; }
    if (!varma && muisti('alkupkuva') === '1') c.hevc = true;
    return c;
  }
  function kokeilu() { return muisti('alkupaani') === '1' || muisti('alkupkuva') === '1'; }

  var juuri = document.getElementById('juuri');
  var video = document.getElementById('video');
  var soitinEl = document.getElementById('soitin');
  var ilmoitusEl = document.getElementById('ilmoitus');

  var token = null;
  var me = null;
  var pino = [];
  var kohd = null;

  // ------------------------------------------------------------ apurit

  function el(tag, cls, txt) {
    var e = document.createElement(tag);
    if (cls) e.className = cls;
    if (txt !== undefined && txt !== null) e.textContent = txt;
    return e;
  }
  function lisaa(p) {
    for (var i = 1; i < arguments.length; i++) if (arguments[i]) p.appendChild(arguments[i]);
    return p;
  }
  function tyhjenna(n) { while (n.firstChild) n.removeChild(n.firstChild); }
  function muisti(k, v) {
    try {
      if (v === undefined) return window.localStorage.getItem('media.' + k);
      if (v === null) window.localStorage.removeItem('media.' + k);
      else window.localStorage.setItem('media.' + k, String(v));
    } catch (e) { /* ei tallennusta: asetukset koskevat vain tätä käynnistystä */ }
    return null;
  }
  // ------------------------------------------------------------ kielet (0.4.0)

  // Käännökset: suomenkielinen teksti → [en, se, sv, nb, de, zh]; 0 = ei käännöstä, näkyy suomeksi. {x} täytetään
  // ajossa. Sanasto on sama kuin selaimessa ja Android TV -sovelluksessa; pohjoissaameksi vain niissä jo olevat tekstit.
  // Testi tizen/testi/tekstit_testi.py vaatii, että jokaisella tekstillä on rivi eikä rivejä jää käyttämättä.
  var TEKSTIT = {
    // yhteiset
    'Ladataan…': ['Loading…', 'Láddemin…', 'Laddar…', 'Laster…', 'Wird geladen…', '正在加载…'],
    'Yritä uudelleen': ['Try again', 'Geahččal ođđasit', 'Försök igen', 'Prøv igjen', 'Erneut versuchen', '重试'],
    'Jotain meni pieleen.': ['Something went wrong.', 'Juoga manai boastut.', 'Något gick fel.', 'Noe gikk galt.', 'Etwas ist schiefgelaufen.', '出了点问题。'],
    'Jotain meni pieleen ({koodi}).': ['Something went wrong ({koodi}).', 'Juoga manai boastut ({koodi}).', 'Något gick fel ({koodi}).', 'Noe gikk galt ({koodi}).', 'Etwas ist schiefgelaufen ({koodi}).', '出了点问题（{koodi}）。'],
    'Yhteys Deplexiin ei toimi. Tarkista television verkko.': ['Cannot reach Deplex. Check the TV\'s network connection.', 'Ii oaččo oktavuođa bálvái.', 'Ingen anslutning till Deplex. Kontrollera tv:ns nätverk.', 'Får ikke kontakt med Deplex. Sjekk TV-ens nettverk.', 'Keine Verbindung zu Deplex. Prüfe das Netzwerk des Fernsehers.', '无法连接到 Deplex。请检查电视的网络。'],
    'Valitse profiili.': ['Choose a profile.', 0, 'Välj en profil.', 'Velg en profil.', 'Wähle ein Profil.', '请选择用户。'],
    'Deplex ei vastaa': ['Deplex is not responding', 0, 'Deplex svarar inte', 'Deplex svarer ikke', 'Deplex antwortet nicht', 'Deplex 无响应'],
    'Kaikki': ['All', 'Buot', 'Alla', 'Alle', 'Alle', '全部'],
    'päällä': ['on', 0, 'på', 'på', 'an', '开'],
    'pois': ['off', 0, 'av', 'av', 'aus', '关'],
    '{n} min': ['{n} min', '{n} min', '{n} min', '{n} min', '{n} min', '{n} 分钟'],

    // liittäminen ja profiilit
    'Liitä televisio Deplexiin': ['Connect this TV to Deplex', 'Lahte TV', 'Anslut tv:n till Deplex', 'Koble TV-en til Deplex', 'Fernseher mit Deplex verbinden', '将这台电视连接到 Deplex'],
    'Avaa puhelimella tai tietokoneella': ['Open on a phone or computer', 0, 'Öppna på telefon eller dator', 'Åpne på telefon eller datamaskin', 'Auf dem Handy oder Computer öffnen', '在手机或电脑上打开'],
    'Haetaan koodia…': ['Getting a code…', 0, 'Hämtar kod…', 'Henter kode…', 'Code wird geholt…', '正在获取代码…'],
    'Uusi koodi': ['New code', 'Ođđa koda', 'Ny kod', 'Ny kode', 'Neuer Code', '新代码'],
    'Kirjoita koodi ja hyväksy laite. Koodi on voimassa {n} minuuttia.': ['Enter the code and approve the device. The code is valid for {n} minutes.', 0, 'Skriv in koden och godkänn enheten. Koden gäller i {n} minuter.', 'Skriv inn koden og godkjenn enheten. Koden gjelder i {n} minutter.', 'Gib den Code ein und bestätige das Gerät. Der Code gilt {n} Minuten.', '输入代码并批准设备。代码有效期为 {n} 分钟。'],
    'Liittäminen hylättiin.': ['Connection was rejected.', 'Lahttin hilgojuvvui.', 'Anslutningen avvisades.', 'Tilkoblingen ble avvist.', 'Die Verbindung wurde abgelehnt.', '连接被拒绝。'],
    'Koodi vanheni.': ['The code expired.', 'Koda boarásmuvai.', 'Koden har gått ut.', 'Koden har utløpt.', 'Der Code ist abgelaufen.', '代码已过期。'],
    'Kuka katsoo?': ['Who\'s watching?', 'Gii geahččá?', 'Vem tittar?', 'Hvem ser på?', 'Wer schaut zu?', '谁在观看？'],
    'PIN-koodi': ['PIN', 'PIN-koda', 'PIN-kod', 'PIN-kode', 'PIN', 'PIN 码'],
    'Lapsi': ['Child', 'Mánná', 'Barn', 'Barn', 'Kind', '儿童'],
    'Väärä PIN-koodi.': ['Wrong PIN.', 'Boastu PIN-koda.', 'Fel PIN-kod.', 'Feil PIN-kode.', 'Falsche PIN.', 'PIN 码错误。'],
    'Väärä PIN-koodi. Yrityksiä jäljellä {n}.': ['Wrong PIN. Attempts left: {n}.', 'Boastu PIN-koda. {n} geahččaleami báhcet.', 'Fel PIN-kod. {n} försök kvar.', 'Feil PIN-kode. {n} forsøk igjen.', 'Falsche PIN. Verbleibende Versuche: {n}.', 'PIN 码错误。还剩 {n} 次机会。'],
    'PIN-koodi on lukittu hetkeksi liian monen yrityksen takia.': ['The PIN is locked for a while after too many attempts.', 'Profiila lea lohkkašuvvon veaháš áigái.', 'PIN-koden är låst en stund efter för många försök.', 'PIN-koden er låst en stund etter for mange forsøk.', 'Die PIN ist nach zu vielen Versuchen vorübergehend gesperrt.', '尝试次数过多，PIN 码暂时被锁定。'],
    'Pääprofiilille pitää ensin asettaa PIN-koodi selaimessa.': ['Set a PIN for the main profile in the browser first.', 'Váldoprofiilii ferte vuos bidjat PIN-koda neahttaloganas.', 'Välj först en PIN-kod för huvudprofilen i webbläsaren.', 'Velg først en PIN-kode for hovedprofilen i nettleseren.', 'Lege zuerst im Browser eine PIN für das Hauptprofil fest.', '请先在浏览器中为主用户设置 PIN 码。'],

    // päänäkymä
    'Koti': ['Home', 'Ruoktu', 'Hem', 'Hjem', 'Start', '首页'],
    'Haku': ['Search', 'Oza', 'Sök', 'Søk', 'Suche', '搜索'],
    'Suora TV': ['Live TV', 'Njuolggo-TV', 'Direkt-tv', 'Direkte-TV', 'Live-TV', '电视直播'],
    'Tallenteet': ['Recordings', 'Báddemat', 'Inspelningar', 'Opptak', 'Aufnahmen', '录像'],
    'Asetukset': ['Settings', 'Ásahusat', 'Inställningar', 'Innstillinger', 'Einstellungen', '设置'],
    'Jatka katselua': ['Continue watching', 'Joatkke geahččama', 'Fortsätt titta', 'Fortsett å se', 'Weiterschauen', '继续观看'],
    'Seuraavaksi': ['Next up', 'Boahtte', 'Härnäst', 'Neste', 'Als Nächstes', '接下来'],
    'Uutta sinulle': ['New for you', 'Ođas dutnje', 'Nytt för dig', 'Nytt for deg', 'Neu für dich', '为你上新'],
    'Sinulle': ['For you', 'Dutnje', 'För dig', 'For deg', 'Für dich', '为你推荐'],
    'Oma lista': ['My list', 'Mu listu', 'Min lista', 'Min liste', 'Meine Liste', '我的片单'],
    'Uusimmat': ['Latest', 0, 'Senaste', 'Nyeste', 'Neueste', '最新'],
    'Satunnaisia elokuvia': ['Random movies', 'Sahtedohko filmmat', 'Slumpmässiga filmer', 'Tilfeldige filmer', 'Zufällige Filme', '随机电影'],
    'Satunnaisia sarjoja': ['Random series', 'Sahtedohko ráiddut', 'Slumpmässiga serier', 'Tilfeldige serier', 'Zufällige Serien', '随机剧集'],
    'Katsomattomia elokuvia': ['Unwatched movies', 'Geahččakeahtes filmmat', 'Osedda filmer', 'Usette filmer', 'Ungesehene Filme', '未观看的电影'],
    'Katsomattomia sarjoja': ['Unwatched series', 'Geahččakeahtes ráiddut', 'Osedda serier', 'Usette serier', 'Ungesehene Serien', '未观看的剧集'],
    'Koska tykkäsit: {nimi}': ['Because you liked {nimi}', 'Danne go liikojit: {nimi}', 'Eftersom du gillade {nimi}', 'Fordi du likte {nimi}', 'Weil dir „{nimi}“ gefallen hat', '因为你喜欢《{nimi}》'],
    'Koska katsoit: {nimi}': ['Because you watched {nimi}', 'Danne go gehččet: {nimi}', 'Eftersom du såg {nimi}', 'Fordi du så {nimi}', 'Weil du „{nimi}“ gesehen hast', '因为你看过《{nimi}》'],
    'Ei vielä mitään näytettävää. Valitse vasemmalta kirjasto tai Suora TV.': ['Nothing to show yet. Choose a library or Live TV on the left.', 0, 'Inget att visa än. Välj ett bibliotek eller Direkt-tv till vänster.', 'Ingenting å vise ennå. Velg et bibliotek eller Direkte-TV til venstre.', 'Noch nichts zu zeigen. Wähle links eine Mediathek oder Live-TV.', '暂无内容。请在左侧选择媒体库或电视直播。'],
    'Kirjoita nimi': ['Type a title', 'Čále nama', 'Skriv ett namn', 'Skriv et navn', 'Titel eingeben', '输入名称'],
    'Paina OK ja kirjoita.': ['Press OK and type.', 0, 'Tryck på OK och skriv.', 'Trykk på OK og skriv.', 'Drücke OK und tippe.', '按 OK 后输入。'],
    'Kirjoita vähintään kaksi merkkiä.': ['Type at least two characters.', 'Čále unnimusat guokte bustáva.', 'Skriv minst två tecken.', 'Skriv minst to tegn.', 'Gib mindestens zwei Zeichen ein.', '请至少输入两个字符。'],
    'Haetaan…': ['Searching…', 'Ohcamin…', 'Söker…', 'Søker…', 'Suche läuft…', '正在搜索…'],
    'Ei tuloksia.': ['No results.', 'Ii gávdnon mihkkege.', 'Inga träffar.', 'Ingen treff.', 'Keine Treffer.', '没有结果。'],
    'Tallennus on vielä kesken.': ['The recording is still in progress.', 0, 'Inspelningen pågår fortfarande.', 'Opptaket pågår fortsatt.', 'Die Aufnahme läuft noch.', '录制仍在进行中。'],
    'Tallenteita ei vielä ole. Tallennus ajastetaan puhelimella tai tietokoneella.': ['No recordings yet. Recordings are scheduled on a phone or computer.', 'Báddemat eai vel leat.', 'Inga inspelningar ännu. Inspelningar planeras på telefon eller dator.', 'Ingen opptak ennå. Opptak planlegges på telefon eller datamaskin.', 'Noch keine Aufnahmen. Aufnahmen werden auf dem Handy oder Computer geplant.', '还没有录像。请在手机或电脑上安排录制。'],

    // kirjasto: järjestys, kategoria ja ikä
    'Järjestys': ['Sort', 'Ortnet', 'Sortering', 'Sortering', 'Sortierung', '排序'],
    'Kategoria': ['Category', 0, 'Kategori', 'Kategori', 'Kategorie', '类别'],
    'Ikä': ['Age', 0, 'Ålder', 'Alder', 'Alter', '年龄'],
    'Tyhjennä': ['Clear', 0, 'Rensa', 'Nullstill', 'Zurücksetzen', '清除'],
    'OK vaihtaa suunnan': ['OK changes the direction', 0, 'OK byter riktning', 'OK bytter retning', 'OK kehrt die Reihenfolge um', '按 OK 切换方向'],
    'Nimi': ['Title', 'Namma', 'Namn', 'Navn', 'Titel', '名称'],
    'Julkaisuvuosi': ['Release year', 'Almmustahttinjahki', 'Utgivningsår', 'Utgivelsesår', 'Erscheinungsjahr', '发行年份'],
    'Lisätty': ['Added', 'Lasihuvvon', 'Tillagd', 'Lagt til', 'Hinzugefügt', '添加时间'],
    'Arvio': ['Rating', 'Árvvoštallan', 'Betyg', 'Vurdering', 'Bewertung', '评分'],
    'Pituus': ['Length', 0, 'Längd', 'Lengde', 'Länge', '时长'],
    'A–Ö': ['A–Z', 0, 'A–Ö', 'A–Å', 'A–Z', 'A–Z'],
    'Ö–A': ['Z–A', 0, 'Ö–A', 'Å–A', 'Z–A', 'Z–A'],
    'vanhin ensin': ['oldest first', 0, 'äldst först', 'eldste først', 'älteste zuerst', '最早优先'],
    'uusin ensin': ['newest first', 0, 'nyast först', 'nyeste først', 'neueste zuerst', '最新优先'],
    'heikoin ensin': ['lowest first', 0, 'lägst först', 'lavest først', 'schlechteste zuerst', '最低优先'],
    'paras ensin': ['best first', 0, 'bäst först', 'best først', 'beste zuerst', '最高优先'],
    'lyhin ensin': ['shortest first', 0, 'kortast först', 'kortest først', 'kürzeste zuerst', '最短优先'],
    'pisin ensin': ['longest first', 0, 'längst först', 'lengst først', 'längste zuerst', '最长优先'],
    '1 elokuva': ['1 movie', 0, '1 film', '1 film', '1 Film', '1 部电影'],
    '{n} elokuvaa': ['{n} movies', '{n} filbmá', '{n} filmer', '{n} filmer', '{n} Filme', '{n} 部电影'],
    '1 sarja': ['1 series', 0, '1 serie', '1 serie', '1 Serie', '1 部剧集'],
    '{n} sarjaa': ['{n} series', '{n} ráiddu', '{n} serier', '{n} serier', '{n} Serien', '{n} 部剧集'],
    '1 video': ['1 video', 0, '1 video', '1 video', '1 Video', '1 个视频'],
    '{n} videota': ['{n} videos', 0, '{n} videor', '{n} videoer', '{n} Videos', '{n} 个视频'],
    'Ei osumia näillä valinnoilla.': ['No matches for these choices.', 0, 'Inga träffar med de här valen.', 'Ingen treff med disse valgene.', 'Keine Treffer für diese Auswahl.', '没有符合这些条件的内容。'],
    'Kirjasto on tyhjä.': ['The library is empty.', 0, 'Biblioteket är tomt.', 'Biblioteket er tomt.', 'Die Mediathek ist leer.', '媒体库为空。'],
    'Scifi-komedia': ['Sci-fi comedy', 0, 'Sci-fi-komedi', 'Sci-fi-komedie', 'Sci-Fi-Komödie', '科幻喜剧'],
    'Romanttinen komedia': ['Romantic comedy', 0, 'Romantisk komedi', 'Romantisk komedie', 'Romantische Komödie', '浪漫喜剧'],
    'Toimintakomedia': ['Action comedy', 0, 'Actionkomedi', 'Actionkomedie', 'Actionkomödie', '动作喜剧'],
    'Sotadraama': ['War drama', 0, 'Krigsdrama', 'Krigsdrama', 'Kriegsdrama', '战争剧情'],
    'Kauhukomedia': ['Horror comedy', 0, 'Skräckkomedi', 'Skrekkomedie', 'Horrorkomödie', '恐怖喜剧'],
    'Animaatio': ['Animation', 0, 'Animerat', 'Animasjon', 'Animation', '动画'],
    'Dokumentti': ['Documentary', 0, 'Dokumentär', 'Dokumentar', 'Dokumentation', '纪录片'],
    'Draama': ['Drama', 0, 'Drama', 'Drama', 'Drama', '剧情'],
    'Fantasia': ['Fantasy', 0, 'Fantasy', 'Fantasy', 'Fantasy', '奇幻'],
    'Historia': ['History', 0, 'Historia', 'Historie', 'Historie', '历史'],
    'Jännitys': ['Thriller', 0, 'Thriller', 'Thriller', 'Thriller', '惊悚'],
    'Kauhu': ['Horror', 0, 'Skräck', 'Skrekk', 'Horror', '恐怖'],
    'Komedia': ['Comedy', 0, 'Komedi', 'Komedie', 'Komödie', '喜剧'],
    'Länkkäri': ['Western', 0, 'Western', 'Western', 'Western', '西部片'],
    'Lapset': ['Children', 0, 'Barn', 'Barn', 'Kinder', '儿童'],
    'Musiikki': ['Music', 'Musihkka', 'Musik', 'Musikk', 'Musik', '音乐'],
    'Mysteeri': ['Mystery', 0, 'Mysterium', 'Mysterium', 'Mystery', '悬疑'],
    'Perhe': ['Family', 'Bearaš', 'Familj', 'Familie', 'Familie', '家庭'],
    'Rikos': ['Crime', 0, 'Kriminal', 'Krim', 'Krimi', '犯罪'],
    'Romanssi': ['Romance', 0, 'Romantik', 'Romantikk', 'Romanze', '爱情'],
    'Scifi': ['Sci-fi', 0, 'Sci-fi', 'Sci-fi', 'Science-Fiction', '科幻'],
    'Seikkailu': ['Adventure', 0, 'Äventyr', 'Eventyr', 'Abenteuer', '冒险'],
    'Sota': ['War', 0, 'Krig', 'Krig', 'Krieg', '战争'],
    'Toiminta': ['Action', 0, 'Action', 'Action', 'Action', '动作'],
    'Tosi-TV': ['Reality TV', 0, 'Reality-tv', 'Reality-TV', 'Reality-TV', '真人秀'],
    'Teinit': ['Teens', 0, 'Tonåringar', 'Tenåringer', 'Jugendliche', '青少年'],
    'Aikuisen kanssa': ['With an adult', 0, 'Med en vuxen', 'Med en voksen', 'Mit Erwachsenen', '需成人陪同'],
    'K-18': ['18+', 0, '18+', '18+', 'Ab 18', '18+'],

    // suora TV ja ohjelmaopas
    'Ohjelmaopas': ['Programme guide', 'Prográmmaoahpis', 'Tablå', 'Programoversikt', 'Programmführer', '节目表'],
    'Kaikkien kanavien ohjelmat': ['Programmes on all channels', 'Buot kanálaid prográmmat', 'Program på alla kanaler', 'Programmer på alle kanaler', 'Sendungen auf allen Sendern', '所有频道的节目'],
    'Suora TV ei ole käytössä tällä profiililla.': ['Live TV is not available on this profile.', 0, 'Direkt-tv är inte tillgängligt i den här profilen.', 'Direkte-TV er ikke tilgjengelig på denne profilen.', 'Live-TV ist in diesem Profil nicht verfügbar.', '该用户无法使用电视直播。'],
    '▲▼ kanava · ◀▶ ohjelma · OK katso · Takaisin': ['▲▼ channel · ◀▶ programme · OK watch · Back', '▲▼ kanála · ◀▶ prográmma · OK geahča · Ruovttoluotta', '▲▼ kanal · ◀▶ program · OK titta · Tillbaka', '▲▼ kanal · ◀▶ program · OK se · Tilbake', '▲▼ Sender · ◀▶ Sendung · OK ansehen · Zurück', '▲▼ 频道 · ◀▶ 节目 · OK 观看 · 返回'],
    'Tänään': ['Today', 'Odne', 'I dag', 'I dag', 'Heute', '今天'],
    'Su': ['Sun', 0, 'Sön', 'Søn', 'So', '周日'],
    'Ma': ['Mon', 0, 'Mån', 'Man', 'Mo', '周一'],
    'Ti': ['Tue', 0, 'Tis', 'Tir', 'Di', '周二'],
    'Ke': ['Wed', 0, 'Ons', 'Ons', 'Mi', '周三'],
    'To': ['Thu', 0, 'Tor', 'Tor', 'Do', '周四'],
    'Pe': ['Fri', 0, 'Fre', 'Fre', 'Fr', '周五'],
    'La': ['Sat', 0, 'Lör', 'Lør', 'Sa', '周六'],
    'Opasta ei saatu. OK yrittää uudelleen.': ['Could not get the guide. OK tries again.', 0, 'Tablån kunde inte hämtas. OK försöker igen.', 'Fikk ikke hentet programoversikten. OK prøver igjen.', 'Programmführer nicht verfügbar. OK versucht es erneut.', '无法获取节目表。按 OK 重试。'],
    'Ei ohjelmatietoja': ['No programme information', 'Ii prográmmadieđuid', 'Ingen programinformation', 'Ingen programinformasjon', 'Keine Programminformationen', '暂无节目信息'],
    'Alkaa klo {klo}': ['Starts at {klo}', 'Álgá dii. {klo}', 'Börjar kl. {klo}', 'Starter kl. {klo}', 'Beginnt um {klo}', '{klo} 开始'],
    'Alkaa {paiva} klo {klo}': ['Starts {paiva} at {klo}', 0, 'Börjar {paiva} kl. {klo}', 'Starter {paiva} kl. {klo}', 'Beginnt {paiva} um {klo}', '{paiva} {klo} 开始'],
    'Ohjelma on jo päättynyt': ['The programme has already ended', 'Prográmma lea juo nohkan', 'Programmet har redan slutat', 'Programmet er allerede slutt', 'Die Sendung ist bereits vorbei', '该节目已经结束'],

    // asetukset ja laitteen tiedot
    'Profiili': ['Profile', 'Profiila', 'Profil', 'Profil', 'Profil', '用户'],
    'Deplex kevyt {versio}': ['Deplex Lite {versio}', 'Deplex Lite {versio}', 'Deplex Lite {versio}', 'Deplex Lite {versio}', 'Deplex Lite {versio}', 'Deplex Lite {versio}'],
    'päivittyy itsestään': ['updates automatically', 0, 'uppdateras automatiskt', 'oppdateres automatisk', 'aktualisiert sich selbst', '自动更新'],
    'viimeksi haettu versio': ['last downloaded version', 0, 'senast hämtade versionen', 'sist hentede versjon', 'zuletzt geladene Version', '上次下载的版本'],
    'asennuspaketin versio': ['version from the installed package', 0, 'versionen i installationspaketet', 'versjonen i installasjonspakken', 'Version aus dem Installationspaket', '安装包中的版本'],
    'Suoran TV:n tekstitys': ['Live TV subtitles', 0, 'Undertexter i direkt-tv', 'Undertekster på direkte-TV', 'Live-TV-Untertitel', '电视直播字幕'],
    'Alkuperäinen ääni (kokeilu)': ['Original audio (experimental)', 0, 'Originalljud (test)', 'Originallyd (test)', 'Originalton (Test)', '原始音频（试验）'],
    'Alkuperäinen kuva (kokeilu)': ['Original video (experimental)', 0, 'Originalbild (test)', 'Originalbilde (test)', 'Originalbild (Test)', '原始画面（试验）'],
    'Vaihda profiilia': ['Switch profile', 'Molsso profiilla', 'Byt profil', 'Bytt profil', 'Profil wechseln', '切换用户'],
    'Tietoja laitteesta': ['About this device', 0, 'Om enheten', 'Om enheten', 'Über dieses Gerät', '关于此设备'],
    'Kirjaudu ulos tältä televisiolta': ['Sign out of this TV', 'Čálit olggos dán TV:s', 'Logga ut från den här tv:n', 'Logg ut av denne TV-en', 'Diesen Fernseher abmelden', '从这台电视退出登录'],
    'Vaihda palvelin': ['Change server', 'Molsso bálvá', 'Byt server', 'Bytt server', 'Server ändern', '更换服务器'],
    'Kokeilut: televisio toistaa äänen (AC-3) tai kuvan (HEVC) sellaisenaan ilman palvelimen muunnosta. Jos ääni tai kuva puuttuu, kytke kokeilu pois.': ['Experiments: the TV plays the audio (AC-3) or video (HEVC) as it is, without conversion on the server. If sound or picture is missing, turn the experiment off.', 0, 'Tester: tv:n spelar upp ljudet (AC-3) eller bilden (HEVC) som de är, utan konvertering på servern. Stäng av testet om ljud eller bild saknas.', 'Tester: TV-en spiller av lyden (AC-3) eller bildet (HEVC) som det er, uten konvertering på serveren. Slå av testen hvis lyd eller bilde mangler.', 'Tests: Der Fernseher gibt Ton (AC-3) oder Bild (HEVC) unverändert wieder, ohne Umwandlung auf dem Server. Wenn Ton oder Bild fehlt, schalte den Test aus.', '试验：电视直接播放音频（AC-3）或视频（HEVC），服务器不转换。如果没有声音或画面，请关闭试验。'],
    'Viimeisimmät tapahtumat': ['Latest events', 0, 'Senaste händelser', 'Siste hendelser', 'Letzte Ereignisse', '最近事件'],

    // elokuvan ja sarjan sivu
    'Toista': ['Play', 'Čájet', 'Spela', 'Spill av', 'Abspielen', '播放'],
    'Alusta': ['From the start', 'Álggu rájes', 'Från början', 'Fra begynnelsen', 'Von Anfang an', '从头开始'],
    'Jatka kohdasta {aika}': ['Resume from {aika}', 'Joatkke {aika} rájes', 'Fortsätt från {aika}', 'Fortsett fra {aika}', 'Fortsetzen ab {aika}', '从 {aika} 继续'],
    'Kausi {n}': ['Season {n}', 'Áigodat {n}', 'Säsong {n}', 'Sesong {n}', 'Staffel {n}', '第 {n} 季'],
    'Erikoisjaksot': ['Specials', 'Earenoamáš oasit', 'Specialavsnitt', 'Spesialepisoder', 'Specials', '特别篇'],
    'Kausi {k}, jakso {j}': ['Season {k}, episode {j}', 'Áigodat {k}, oassi {j}', 'Säsong {k}, avsnitt {j}', 'Sesong {k}, episode {j}', 'Staffel {k}, Folge {j}', '第 {k} 季第 {j} 集'],
    'K{k} J{j}': ['S{k} E{j}', 'Á{k} O{j}', 'S{k} A{j}', 'S{k} E{j}', 'S{k} F{j}', '第{k}季 第{j}集'],
    'Ei jaksoja.': ['No episodes.', 0, 'Inga avsnitt.', 'Ingen episoder.', 'Keine Folgen.', '没有剧集。'],
    'Ääni': ['Audio', 'Jietna', 'Ljud', 'Lyd', 'Ton', '音频'],
    'Tekstitys': ['Subtitles', 'Teavsttat', 'Undertexter', 'Undertekster', 'Untertitel', '字幕'],
    'Ääni ja tekstitys': ['Audio and subtitles', 0, 'Ljud och undertexter', 'Lyd og undertekster', 'Ton und Untertitel', '音频和字幕'],
    'Oletus': ['Default', 'Standárda', 'Standard', 'Standard', 'Standard', '默认'],
    'Ei tekstitystä': ['No subtitles', 'Ii teavsttaid', 'Inga undertexter', 'Ingen undertekster', 'Keine Untertitel', '无字幕'],
    'Sarjan ääni': ['Series audio', 0, 'Seriens ljud', 'Seriens lyd', 'Ton der Serie', '全剧音频'],
    'Sarjan tekstitys': ['Series subtitles', 0, 'Seriens undertexter', 'Seriens undertekster', 'Untertitel der Serie', '全剧字幕'],
    'Kauden ääni': ['Season audio', 0, 'Säsongens ljud', 'Sesongens lyd', 'Ton der Staffel', '本季音频'],
    'Kauden tekstitys': ['Season subtitles', 0, 'Säsongens undertexter', 'Sesongens undertekster', 'Untertitel der Staffel', '本季字幕'],
    'kuten sarjassa': ['same as series', 0, 'som för serien', 'som for serien', 'wie bei der Serie', '与全剧相同'],
    'Raita {n}': ['Track {n}', 0, 'Spår {n}', 'Spor {n}', 'Spur {n}', '音轨 {n}'],
    '{nimi} (pakotettu)': ['{nimi} (forced)', 0, '{nimi} (tvingad)', '{nimi} (tvungen)', '{nimi} (erzwungen)', '{nimi}（强制）'],
    '{nimi} (kuvailutulkkaus)': ['{nimi} (audio description)', '{nimi} (oaidnindulkon)', '{nimi} (syntolkning)', '{nimi} (synstolking)', '{nimi} (Audiodeskription)', '{nimi}（口述影像）'],
    '{nimi} (kommenttiraita)': ['{nimi} (commentary)', '{nimi} (kommentárluodda)', '{nimi} (kommentarspår)', '{nimi} (kommentarspor)', '{nimi} (Kommentar)', '{nimi}（评论音轨）'],
    '{nimi} (kuvaan piirretty)': ['{nimi} (burned in)', 0, '{nimi} (inbränd)', '{nimi} (innbrent)', '{nimi} (eingebrannt)', '{nimi}（内嵌）'],
    'Pyydä puuttuvat jaksot ({n})': ['Request missing episodes ({n})', 'Bivdde váilevaš osiid ({n})', 'Be om saknade avsnitt ({n})', 'Be om manglende episoder ({n})', 'Fehlende Folgen anfordern ({n})', '请求缺失的剧集（{n}）'],
    '1 jakso puuttuu': ['1 episode missing', '1 oassi váilu', '1 avsnitt saknas', '1 episode mangler', '1 Folge fehlt', '缺少 1 集'],
    '{n} jaksoa puuttuu': ['{n} episodes missing', '{n} oasi váilot', '{n} avsnitt saknas', '{n} episoder mangler', '{n} Folgen fehlen', '缺少 {n} 集'],
    'Pyydetty, jaksoja haetaan': ['Requested, searching for episodes', 0, 'Begärt, avsnitten söks', 'Forespurt, søker etter episoder', 'Angefordert, Folgen werden gesucht', '已请求，正在搜索剧集'],
    'Pyyntö ei onnistunut, yritä uudelleen': ['The request failed, try again', 'Bivdda ii lihkostuvvan', 'Begäran misslyckades, försök igen', 'Forespørselen mislyktes, prøv igjen', 'Anforderung fehlgeschlagen, versuche es erneut', '请求失败，请重试'],
    'Ei minun juttuni': ['Not for me', 'Ii munnje', 'Inte för mig', 'Ikke noe for meg', 'Nichts für mich', '不感兴趣'],
    'Pidin': ['I liked it', 'Liikojin', 'Jag gillade den', 'Jeg likte den', 'Hat mir gefallen', '喜欢'],
    'Rakastin': ['I loved it', 'Ráhkistin', 'Jag älskade den', 'Jeg elsket den', 'Hab ich geliebt', '超爱'],
    'Lisämateriaalit': ['Extras', 'Lassemateriála', 'Extramaterial', 'Ekstramateriale', 'Extras', '花絮'],
    'Lisämateriaalit ({n})': ['Extras ({n})', 'Lassemateriála ({n})', 'Extramaterial ({n})', 'Ekstramateriale ({n})', 'Extras ({n})', '花絮（{n}）'],
    'Lisämateriaali': ['Extra', 'Lassemateriála', 'Extramaterial', 'Ekstramateriale', 'Extra', '花絮'],
    'Kulissien takaa': ['Behind the scenes', 'Kulissaid duohken', 'Bakom kulisserna', 'Bak kulissene', 'Hinter den Kulissen', '幕后花絮'],
    'Poistettu kohtaus': ['Deleted scene', 'Sihkkojuvvon scena', 'Borttagen scen', 'Slettet scene', 'Entfallene Szene', '删减片段'],
    'Featurette': ['Featurette', 'Featurette', 'Featurette', 'Featurette', 'Featurette', '特辑'],
    'Haastattelu': ['Interview', 'Jearahallan', 'Intervju', 'Intervju', 'Interview', '访谈'],
    'Kohtaus': ['Scene', 'Scena', 'Scen', 'Scene', 'Szene', '片段'],
    'Lyhytelokuva': ['Short film', 'Oanehisfilbma', 'Kortfilm', 'Kortfilm', 'Kurzfilm', '短片'],
    'Traileri': ['Trailer', 'Ovdačájáhus', 'Trailer', 'Trailer', 'Trailer', '预告片'],
    'Klippi': ['Clip', 'Klihppa', 'Klipp', 'Klipp', 'Clip', '剪辑'],

    // soitin
    'Avataan…': ['Opening…', 0, 'Öppnar…', 'Åpner…', 'Wird geöffnet…', '正在打开…'],
    'Tauko': ['Paused', 'Pausa', 'Paus', 'Pause', 'Pause', '已暂停'],
    'OK: tauko · ◀ ▶: siirry · ▲ ▼: tekstitys ja ääni · Takaisin: lopeta': ['OK: pause · ◀ ▶: skip · ▲ ▼: subtitles and audio · Back: stop', 0, 'OK: paus · ◀ ▶: hoppa · ▲ ▼: undertexter och ljud · Tillbaka: avsluta', 'OK: pause · ◀ ▶: hopp · ▲ ▼: undertekster og lyd · Tilbake: avslutt', 'OK: Pause · ◀ ▶: springen · ▲ ▼: Untertitel und Ton · Zurück: beenden', 'OK：暂停 · ◀ ▶：跳转 · ▲ ▼：字幕和音频 · 返回：停止'],
    'OK: tauko · ◀ ▶: siirry · ▲: kohtaukset · ▼: tekstitys ja ääni · Takaisin: lopeta': ['OK: pause · ◀ ▶: skip · ▲: scenes · ▼: subtitles and audio · Back: stop', 0, 'OK: paus · ◀ ▶: hoppa · ▲: scener · ▼: undertexter och ljud · Tillbaka: avsluta', 'OK: pause · ◀ ▶: hopp · ▲: scener · ▼: undertekster og lyd · Tilbake: avslutt', 'OK: Pause · ◀ ▶: springen · ▲: Szenen · ▼: Untertitel und Ton · Zurück: beenden', 'OK：暂停 · ◀ ▶：跳转 · ▲：场景 · ▼：字幕和音频 · 返回：停止'],
    '▲ ▼: vaihda kanavaa · Takaisin: lopeta': ['▲ ▼: change channel · Back: stop', 0, '▲ ▼: byt kanal · Tillbaka: avsluta', '▲ ▼: bytt kanal · Tilbake: avslutt', '▲ ▼: Sender wechseln · Zurück: beenden', '▲ ▼：切换频道 · 返回：停止'],
    '▲ ▼: vaihda kanavaa · OK: tekstitys pois · Takaisin: lopeta': ['▲ ▼: change channel · OK: subtitles off · Back: stop', 0, '▲ ▼: byt kanal · OK: undertexter av · Tillbaka: avsluta', '▲ ▼: bytt kanal · OK: undertekster av · Tilbake: avslutt', '▲ ▼: Sender wechseln · OK: Untertitel aus · Zurück: beenden', '▲ ▼：切换频道 · OK：关闭字幕 · 返回：停止'],
    '▲ ▼: vaihda kanavaa · OK: tekstitys päälle · Takaisin: lopeta': ['▲ ▼: change channel · OK: subtitles on · Back: stop', 0, '▲ ▼: byt kanal · OK: undertexter på · Tillbaka: avsluta', '▲ ▼: bytt kanal · OK: undertekster på · Tilbake: avslutt', '▲ ▼: Sender wechseln · OK: Untertitel an · Zurück: beenden', '▲ ▼：切换频道 · OK：打开字幕 · 返回：停止'],
    'Tekstityksen ajoitus': ['Subtitle timing', 'Teavsttaid áigi', 'Undertexternas tidpunkt', 'Tidspunkt for undertekster', 'Untertitel-Timing', '字幕时间'],
    'Aiemmin (−0,25 s)': ['Earlier (−0.25 s)', 'Árat (−0,25 s)', 'Tidigare (−0,25 s)', 'Tidligere (−0,25 s)', 'Früher (−0,25 s)', '提前（−0.25 秒）'],
    'Myöhemmin (+0,25 s)': ['Later (+0.25 s)', 'Maŋŋil (+0,25 s)', 'Senare (+0,25 s)', 'Senere (+0,25 s)', 'Später (+0,25 s)', '延后（+0.25 秒）'],
    'Nollaa': ['Reset', 'Nulle', 'Nollställ', 'Nullstill', 'Zurücksetzen', '重置'],
    'Kohtaukset': ['Scenes', 'Scenat', 'Scener', 'Scener', 'Szenen', '场景'],
    'Kohtaus {n}': ['Scene {n}', 'Scena {n}', 'Scen {n}', 'Scene {n}', 'Szene {n}', '场景 {n}'],
    'Viiden minuutin välein': ['Every five minutes', 'Juohke viđát minuhta', 'Var femte minut', 'Hvert femte minutt', 'Alle fünf Minuten', '每五分钟'],
    'Alkutunnus': ['Intro', 'Álgomusihkka', 'Vinjett', 'Introduksjon', 'Intro', '片头'],
    'Lopputekstit': ['Credits', 'Loahppateavsttat', 'Eftertexter', 'Rulletekster', 'Abspann', '片尾字幕'],
    'Kertaus': ['Recap', 'Čoahkkáigeassu', 'Sammanfattning', 'Oppsummering', 'Rückblick', '前情回顾'],
    'Seuraava jakso alkaa {n} sekunnin kuluttua': ['Next episode starts in {n} seconds', 'Boahtte oassi álgá {n} sekundda geažes', 'Nästa avsnitt börjar om {n} sekunder', 'Neste episode starter om {n} sekunder', 'Die nächste Folge beginnt in {n} Sekunden', '下一集将在 {n} 秒后开始'],
    'OK: aloita heti · Takaisin: lopeta': ['OK: start now · Back: stop', 0, 'OK: starta nu · Tillbaka: avsluta', 'OK: start nå · Tilbake: avslutt', 'OK: jetzt starten · Zurück: beenden', 'OK：立即开始 · 返回：停止'],
    'Yhteys on hidas: laatu {taso}': ['Slow connection: quality {taso}', 0, 'Långsam anslutning: kvalitet {taso}', 'Treg tilkobling: kvalitet {taso}', 'Langsame Verbindung: Qualität {taso}', '网络较慢：画质 {taso}'],
    'Ikäraja estää toiston tällä profiililla.': ['The age rating blocks playback on this profile.', 0, 'Åldersgränsen hindrar uppspelning i den här profilen.', 'Aldersgrensen hindrer avspilling på denne profilen.', 'Die Altersfreigabe verhindert die Wiedergabe in diesem Profil.', '年龄分级不允许该用户播放。'],
    'Toisto ei alkanut. {syy}': ['Playback did not start. {syy}', 0, 'Uppspelningen startade inte. {syy}', 'Avspillingen startet ikke. {syy}', 'Die Wiedergabe startete nicht. {syy}', '播放未开始。{syy}'],
    'Toisto keskeytyi (virhe {koodi}).': ['Playback stopped (error {koodi}).', 0, 'Uppspelningen avbröts (fel {koodi}).', 'Avspillingen stoppet (feil {koodi}).', 'Wiedergabe abgebrochen (Fehler {koodi}).', '播放中断（错误 {koodi}）。'],
    'Kanava ei auennut. {syy}': ['The channel did not open. {syy}', 0, 'Kanalen öppnades inte. {syy}', 'Kanalen åpnet seg ikke. {syy}', 'Der Sender ließ sich nicht öffnen. {syy}', '频道未能打开。{syy}'],
    'Kaikki antennikanavien paikat ovat käytössä. Kokeile hetken päästä.': ['All antenna tuners are in use. Try again in a moment.', 0, 'Alla antennmottagare används. Försök igen om en stund.', 'Alle antennemottakerne er i bruk. Prøv igjen om litt.', 'Alle Antennen-Tuner sind belegt. Versuche es gleich noch einmal.', '所有天线调谐器都在使用中。请稍后再试。'],
    'Tekstitys ei ole juuri nyt saatavilla tällä kanavalla.': ['Subtitles are not available on this channel right now.', 0, 'Undertexter finns inte just nu på den här kanalen.', 'Undertekster er ikke tilgjengelig på denne kanalen akkurat nå.', 'Untertitel sind auf diesem Sender gerade nicht verfügbar.', '此频道目前没有字幕。'],
    'Tämä ei toistunut alkuperäisenä. Vaihdoin yhteensopivaan muotoon.': ['This did not play in its original format. Switched to a compatible format.', 0, 'Det här spelades inte upp i originalformat. Bytte till ett kompatibelt format.', 'Dette ble ikke spilt av i originalformat. Byttet til et kompatibelt format.', 'Dies lief nicht im Originalformat. Auf ein kompatibles Format umgestellt.', '无法以原始格式播放，已切换为兼容格式。'],

    // etätoisto puhelimesta
    'Puhelimesta': ['From phone', 0, 'Från telefonen', 'Fra telefonen', 'Vom Handy', '来自手机'],
    'Puhelin': ['Phone', 0, 'Telefon', 'Telefon', 'Handy', '手机'],
    'Puhelin lopetti toiston.': ['The phone stopped playback.', 0, 'Telefonen avslutade uppspelningen.', 'Telefonen avsluttet avspillingen.', 'Das Handy hat die Wiedergabe beendet.', '手机已停止播放。'],
    'Puhelimen toisto ei enää ole voimassa. Lähetä uudelleen.': ['The playback from the phone is no longer valid. Send it again.', 0, 'Uppspelningen från telefonen gäller inte längre. Skicka igen.', 'Avspillingen fra telefonen gjelder ikke lenger. Send på nytt.', 'Die Wiedergabe vom Handy ist nicht mehr gültig. Sende erneut.', '来自手机的播放已失效。请重新发送。'],
    'Joku': ['Someone', 0, 'Någon', 'Noen', 'Jemand', '有人'],
    '{kuka} haluaa katsoa televisiosta': ['{kuka} wants to watch on this TV', '{kuka} háliida geahččat TV:s', '{kuka} vill titta på tv:n', '{kuka} vil se på TV-en', '{kuka} möchte auf dem Fernseher schauen', '{kuka} 想在这台电视上观看'],
    'Vastaa {n} s kuluessa. Takaisin hylkää.': ['Answer within {n} s. Back declines.', 'Vástit {n} sekundda siste. Ruovttoluotta hilgu.', 'Svara inom {n} s. Tillbaka avböjer.', 'Svar innen {n} s. Tilbake avslår.', 'Antworte innerhalb von {n} s. Zurück lehnt ab.', '请在 {n} 秒内回答。返回键表示拒绝。'],
    'Salli kerran': ['Allow once', 'Divtte oktii', 'Tillåt en gång', 'Tillat én gang', 'Einmal erlauben', '允许一次'],
    'Salli aina': ['Always allow', 'Divtte álo', 'Tillåt alltid', 'Tillat alltid', 'Immer erlauben', '始终允许'],
    'Hylkää': ['Decline', 'Hilggo', 'Avböj', 'Avslå', 'Ablehnen', '拒绝'],
    'Toisto hylättiin.': ['Playback was declined.', 0, 'Uppspelningen nekades.', 'Avspillingen ble avvist.', 'Die Wiedergabe wurde abgelehnt.', '播放已被拒绝。'],
    'Pyyntö ehti vanhentua.': ['The request expired.', 0, 'Begäran hann gå ut.', 'Forespørselen rakk å utløpe.', 'Die Anfrage ist abgelaufen.', '请求已过期。']
  };
  // Raitojen kielet: tunnisteet ja nimi [fi, en, se, sv, nb, de, zh] (samat nimet kuin selaimessa).
  var KIELINIMET = [
    ['fin fi', 'Suomi', 'Finnish', 'Suomagiella', 'Finska', 'Finsk', 'Finnisch', '芬兰语'],
    ['sme se', 'Pohjoissaame', 'Northern Sámi', 'Davvisámegiella', 'Nordsamiska', 'Nordsamisk', 'Nordsamisch', '北萨米语'],
    ['smn', 'Inarinsaame', 'Inari Sámi', 0, 'Enaresamiska', 'Enaresamisk', 'Inarisamisch', '伊纳里萨米语'],
    ['sms', 'Koltansaame', 'Skolt Sámi', 0, 'Skoltsamiska', 'Skoltesamisk', 'Skoltsamisch', '斯科尔特萨米语'],
    ['smi', 'Saame', 'Sámi', 'Sámegiella', 'Samiska', 'Samisk', 'Samisch', '萨米语'],
    ['swe sv', 'Ruotsi', 'Swedish', 'Ruoŧagiella', 'Svenska', 'Svensk', 'Schwedisch', '瑞典语'],
    ['eng en', 'Englanti', 'English', 'Eaŋgalsgiella', 'Engelska', 'Engelsk', 'Englisch', '英语'],
    ['nor nob nno no nb nn', 'Norja', 'Norwegian', 'Dárogiella', 'Norska', 'Norsk', 'Norwegisch', '挪威语'],
    ['dan da', 'Tanska', 'Danish', 'Dánskkagiella', 'Danska', 'Dansk', 'Dänisch', '丹麦语'],
    ['isl ice is', 'Islanti', 'Icelandic', 'Islánddagiella', 'Isländska', 'Islandsk', 'Isländisch', '冰岛语'],
    ['ger deu de', 'Saksa', 'German', 'Duiskkagiella', 'Tyska', 'Tysk', 'Deutsch', '德语'],
    ['fre fra fr', 'Ranska', 'French', 'Fránskkagiella', 'Franska', 'Fransk', 'Französisch', '法语'],
    ['spa es', 'Espanja', 'Spanish', 'Spánskkagiella', 'Spanska', 'Spansk', 'Spanisch', '西班牙语'],
    ['ita it', 'Italia', 'Italian', 'Itáliagiella', 'Italienska', 'Italiensk', 'Italienisch', '意大利语'],
    ['por pt', 'Portugali', 'Portuguese', 'Portugálagiella', 'Portugisiska', 'Portugisisk', 'Portugiesisch', '葡萄牙语'],
    ['rus ru', 'Venäjä', 'Russian', 'Ruoššagiella', 'Ryska', 'Russisk', 'Russisch', '俄语'],
    ['ukr uk', 'Ukraina', 'Ukrainian', 0, 'Ukrainska', 'Ukrainsk', 'Ukrainisch', '乌克兰语'],
    ['pol pl', 'Puola', 'Polish', 'Polskkagiella', 'Polska', 'Polsk', 'Polnisch', '波兰语'],
    ['est et', 'Viro', 'Estonian', 'Esttegiella', 'Estniska', 'Estisk', 'Estnisch', '爱沙尼亚语'],
    ['dut nld nl', 'Hollanti', 'Dutch', 'Hollánddagiella', 'Nederländska', 'Nederlandsk', 'Niederländisch', '荷兰语'],
    ['jpn ja', 'Japani', 'Japanese', 'Japánagiella', 'Japanska', 'Japansk', 'Japanisch', '日语'],
    ['kor ko', 'Korea', 'Korean', 'Koreagiella', 'Koreanska', 'Koreansk', 'Koreanisch', '韩语'],
    ['chi zho cmn zh', 'Kiina', 'Chinese', 'Kiinnágiella', 'Kinesiska', 'Kinesisk', 'Chinesisch', '中文'],
    ['yue', 'Kantoninkiina', 'Cantonese', 'Kantongiella', 'Kantonesiska', 'Kantonesisk', 'Kantonesisch', '粤语'],
    ['hin hi', 'Hindi', 'Hindi', 'Hindigiella', 'Hindi', 'Hindi', 'Hindi', '印地语'],
    ['tha th', 'Thai', 'Thai', 'Thaigiella', 'Thailändska', 'Thai', 'Thailändisch', '泰语'],
    ['tur tr', 'Turkki', 'Turkish', 'Durkkagiella', 'Turkiska', 'Tyrkisk', 'Türkisch', '土耳其语'],
    ['ara ar', 'Arabia', 'Arabic', 'Árabagiella', 'Arabiska', 'Arabisk', 'Arabisch', '阿拉伯语']
  ];
  var SARAKE = { en: 0, se: 1, sv: 2, nb: 3, de: 4, zh: 5 };
  var KIELET_VALIKKO = [['fi', 'Suomi'], ['en', 'English'], ['se', 'Davvisámegiella'], ['sv', 'Svenska'], ['nb', 'Norsk'], ['de', 'Deutsch'], ['zh', '中文']];
  /** Valinta: tähän televisioon tallennettu kieli → television valikkokieli → englanti (sama järjestys kuin selaimessa). */
  var KIELI = (function () {
    var k = muisti('kieli'), tv = String(navigator.language || '').toLowerCase();
    if (k && (k === 'fi' || SARAKE.hasOwnProperty(k))) return k;
    if (/^(nb|nn|no)(-|$)/.test(tv)) return 'nb';
    tv = tv.split('-')[0];
    return tv === 'fi' || SARAKE.hasOwnProperty(tv) ? tv : 'en';
  })();
  document.documentElement.setAttribute('lang', KIELI);
  /** Teksti valitulla kielellä; `arvot` täyttää {x}-kohdat. */
  function _(s, arvot) {
    var r = KIELI === 'fi' ? null : TEKSTIT[s];
    var t = (r && r[SARAKE[KIELI]]) || s;
    return arvot ? t.replace(/\{(\w+)\}/g, function (kohta, k) { return arvot.hasOwnProperty(k) ? String(arvot[k]) : kohta; }) : t;
  }
  /** "Otsikko: arvo"; kiinassa oma kaksoispiste. */
  function pari(otsikko, arvo) { return otsikko + (KIELI === 'zh' ? '：' : ': ') + arvo; }
  /** Raidan kielitunniste (fin, fi, …) → kielen nimi. */
  var KIELET = (function () {
    var o = {};
    KIELINIMET.forEach(function (r) {
      var nimi = (KIELI !== 'fi' && r[SARAKE[KIELI] + 2]) || r[1];
      r[0].split(' ').forEach(function (k) { o[k] = nimi; });
    });
    return o;
  })();

  // Kielivalinta lippuina: valittu tai kohdistettu kieli näkyy nimenä ja lippuna, muut pelkkänä lippuna. Vaihto kysytään
  // sekä vanhalla että uudella kielellä. Otsikko on kaikilla kielillä, jotta rivin tunnistaa lukematta suomea.
  var KIELI_OTSIKKO = 'Kieli · Language · Giella · Språk · Sprache · 语言';
  var LIPUT = {
    fi: '<svg viewBox="0 0 30 20"><path d="M0,0h30v20h-30z" fill="#FFFFFF"/><path d="M8.3,0h5v20h-5z" fill="#002F6C"/><path d="M0,7.3h30v5.4h-30z" fill="#002F6C"/></svg>',
    en: '<svg viewBox="0 0 30 20"><clipPath id="lp-en"><path d="M0,0h15v20h-15z"/></clipPath><g clip-path="url(#lp-en)"><path d="M0,0h30v20h-30z" fill="#012169"/><path d="M0,0L30,20M30,0L0,20" fill="none" stroke="#FFFFFF" stroke-width="4"/><path d="M0,0L30,20M30,0L0,20" fill="none" stroke="#C8102E" stroke-width="1.4"/><path d="M11.67,0h6.67v20h-6.67z" fill="#FFFFFF"/><path d="M0,6.67h30v6.67h-30z" fill="#FFFFFF"/><path d="M13,0h4v20h-4z" fill="#C8102E"/><path d="M0,8h30v4h-30z" fill="#C8102E"/></g><path d="M15,0h15v20h-15z" fill="#FFFFFF"/><path d="M15,0h15v1.53846h-15z" fill="#B22234"/><path d="M15,3.07692h15v1.53846h-15z" fill="#B22234"/><path d="M15,6.15385h15v1.53846h-15z" fill="#B22234"/><path d="M15,9.23077h15v1.53846h-15z" fill="#B22234"/><path d="M15,12.3077h15v1.53846h-15z" fill="#B22234"/><path d="M15,15.3846h15v1.53846h-15z" fill="#B22234"/><path d="M15,18.4615h15v1.53846h-15z" fill="#B22234"/><path d="M15,0h6.6v10.7692h-6.6z" fill="#0A3161"/><path d="M15.92,1.4a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M17.27,1.4a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M18.62,1.4a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M19.97,1.4a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M16.59,3.1a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M17.94,3.1a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M19.29,3.1a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M20.64,3.1a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M15.92,4.8a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M17.27,4.8a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M18.62,4.8a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M19.97,4.8a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M16.59,6.5a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M17.94,6.5a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M19.29,6.5a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M20.64,6.5a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M15.92,8.2a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M17.27,8.2a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M18.62,8.2a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M19.97,8.2a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M16.59,9.9a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M17.94,9.9a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M19.29,9.9a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/><path d="M20.64,9.9a0.38,0.38 0 1,0 0.76,0a0.38,0.38 0 1,0 -0.76,0z" fill="#FFFFFF"/></svg>',
    se: '<svg viewBox="0 0 30 20"><path d="M0,0h11v20h-11z" fill="#D52B1E"/><path d="M11,0h2v20h-2z" fill="#007229"/><path d="M13,0h2v20h-2z" fill="#FFCE00"/><path d="M15,0h15v20h-15z" fill="#0035AD"/><path d="M13,4.8A5.2,5.2 0 0,0 13,15.2" fill="none" stroke="#0035AD" stroke-width="1.3"/><path d="M13,4.8A5.2,5.2 0 0,1 13,15.2" fill="none" stroke="#D52B1E" stroke-width="1.3"/></svg>',
    sv: '<svg viewBox="0 0 30 20"><path d="M0,0h30v20h-30z" fill="#006AA7"/><path d="M9.4,0h3.75v20h-3.75z" fill="#FECC02"/><path d="M0,8h30v4h-30z" fill="#FECC02"/></svg>',
    nb: '<svg viewBox="0 0 30 20"><path d="M0,0h30v20h-30z" fill="#BA0C2F"/><path d="M8.18,0h5.45v20h-5.45z" fill="#FFFFFF"/><path d="M0,7.5h30v5h-30z" fill="#FFFFFF"/><path d="M9.55,0h2.73v20h-2.73z" fill="#00205B"/><path d="M0,8.75h30v2.5h-30z" fill="#00205B"/></svg>',
    de: '<svg viewBox="0 0 30 20"><path d="M0,0h30v6.67h-30z" fill="#000000"/><path d="M0,6.67h30v6.67h-30z" fill="#DD0000"/><path d="M0,13.33h30v6.67h-30z" fill="#FFCE00"/></svg>',
    zh: '<svg viewBox="0 0 30 20"><path d="M0,0h30v20h-30z" fill="#EE1C25"/><path d="M5.00,2.00L5.67,4.07L7.85,4.07L6.09,5.35L6.76,7.43L5.00,6.15L3.24,7.43L3.91,5.35L2.15,4.07L4.33,4.07z" fill="#FFDE00"/><path d="M10.50,1.13L10.35,1.84L10.98,2.21L10.26,2.28L10.10,2.99L9.81,2.33L9.09,2.41L9.63,1.92L9.33,1.26L9.96,1.62z" fill="#FFDE00"/><path d="M12.77,3.36L12.38,3.97L12.85,4.53L12.14,4.35L11.76,4.97L11.71,4.25L11.00,4.07L11.68,3.80L11.63,3.07L12.09,3.63z" fill="#FFDE00"/><path d="M12.97,6.74L12.36,7.14L12.54,7.84L11.98,7.38L11.37,7.78L11.63,7.10L11.07,6.64L11.79,6.68L12.05,6.00L12.24,6.70z" fill="#FFDE00"/><path d="M10.98,9.17L10.27,9.27L10.14,9.99L9.82,9.34L9.10,9.44L9.62,8.93L9.31,8.28L9.95,8.62L10.47,8.12L10.34,8.83z" fill="#FFDE00"/></svg>'
  };
  // Vahvistuslause kullakin kielellä; kielten nimet oikeassa muodossa (mistä, mihin).
  var KIELI_LAUSE = {
    fi: { t: 'Haluatko vaihtaa kielen {X} {Y}?', ok: 'OK', peru: 'Peruuta',
      x: { fi: 'suomesta', en: 'englannista', se: 'pohjoissaamesta', sv: 'ruotsista', nb: 'norjasta', de: 'saksasta', zh: 'kiinasta' },
      y: { fi: 'suomeen', en: 'englantiin', se: 'pohjoissaameen', sv: 'ruotsiin', nb: 'norjaan', de: 'saksaan', zh: 'kiinaan' } },
    en: { t: 'Do you want to change the language from {X} to {Y}?', ok: 'OK', peru: 'Cancel',
      x: { fi: 'Finnish', en: 'English', se: 'Northern Sámi', sv: 'Swedish', nb: 'Norwegian', de: 'German', zh: 'Chinese' } },
    sv: { t: 'Vill du byta språk från {X} till {Y}?', ok: 'OK', peru: 'Avbryt',
      x: { fi: 'finska', en: 'engelska', se: 'nordsamiska', sv: 'svenska', nb: 'norska', de: 'tyska', zh: 'kinesiska' } },
    nb: { t: 'Vil du bytte språk fra {X} til {Y}?', ok: 'OK', peru: 'Avbryt',
      x: { fi: 'finsk', en: 'engelsk', se: 'nordsamisk', sv: 'svensk', nb: 'norsk', de: 'tysk', zh: 'kinesisk' } },
    de: { t: 'Möchtest du die Sprache von {X} auf {Y} umstellen?', ok: 'OK', peru: 'Abbrechen',
      x: { fi: 'Finnisch', en: 'Englisch', se: 'Nordsamisch', sv: 'Schwedisch', nb: 'Norwegisch', de: 'Deutsch', zh: 'Chinesisch' } },
    zh: { t: '要将语言从{X}切换为{Y}吗？', ok: '确定', peru: '取消',
      x: { fi: '芬兰语', en: '英语', se: '北萨米语', sv: '瑞典语', nb: '挪威语', de: '德语', zh: '中文' } },
    se: { t: 'Hálidatgo molsot giela {X} {Y}?', ok: 'OK', peru: 'Gaskkalduhte',
      x: { fi: 'suomas', en: 'engelasgielas', se: 'sámegielas', sv: 'ruohas', nb: 'darogielas', de: 'tuiskas', zh: 'kinjas' },
      y: { fi: 'suomagillii', en: 'engelasgillii', se: 'sámegillii', sv: 'ruohagillii', nb: 'darogillii', de: 'tuiskagillii', zh: 'kinjagillii' } }
  };
  function kieliLause(kieli, vanha, uusi) {
    var l = KIELI_LAUSE[kieli];
    return l.t.replace('{X}', l.x[vanha]).replace('{Y}', (l.y || l.x)[uusi]);
  }
  /** Kielirivi (liittäminen, profiilit, asetukset). Vaihto lataa sovelluksen uudelleen, jotta kaikki tekstit vaihtuvat. */
  function kielivalinta() {
    var alue = el('div', 'kielivalinta');
    var rivi = el('div', 'kielinapit');
    var valittu = null;
    function avaa(b) {
      var l = rivi.childNodes;
      for (var i = 0; i < l.length; i++) { if (l[i] === b) l[i].classList.add('auki'); else l[i].classList.remove('auki'); }
    }
    KIELET_VALIKKO.forEach(function (k) {
      var nyt = k[0] === KIELI;
      var b = valittava(el('div', 'nappi kielinappi' + (nyt ? ' valittu auki' : '')), function () {
        if (nyt) return;
        Kielivahvistus.avaa(KIELI, k[0], function () {
          muisti('kieli', k[0]);
          Diag.loki('kieli', { kieli: k[0] });
          window.location.reload();
        });
      }, k[1]);
      var nimi = el('span', 'kielinimi', (nyt ? '✓ ' : '') + k[1]);
      var lippu = el('span', 'lippu');
      lippu.innerHTML = LIPUT[k[0]];
      lisaa(b, nimi, lippu);
      b.setAttribute('lang', k[0]);
      b._kohdistui = function () { avaa(b); };
      b._poistui = function () { avaa(valittu); };
      if (nyt) valittu = b;
      rivi.appendChild(b);
    });
    lisaa(alue, el('div', 'kieliotsikko', KIELI_OTSIKKO), rivi);
    return alue;
  }

  // ------------------------------------------------------------ ajat ja ilmoitukset

  function kaksi(n) { return n < 10 ? '0' + n : '' + n; }
  /** Kesto kuten selaimessa ja Android TV:ssä: 1:02:03 tai 2:03. */
  function kesto(s) {
    s = Math.max(0, Math.floor(s || 0));
    var h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60);
    return (h ? h + ':' + kaksi(m) : '' + m) + ':' + kaksi(s % 60);
  }
  /** Kellonaika: suomessa, pohjoissaamessa ja Suomen ruotsissa piste (18.05), muissa kaksoispiste (18:05). */
  function kello(iso) {
    var d = new Date(iso);
    return isNaN(d.getTime()) ? '' : kaksi(d.getHours()) + (KIELI === 'fi' || KIELI === 'se' || KIELI === 'sv' ? '.' : ':') + kaksi(d.getMinutes());
  }
  var KUUKAUDET_EN = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
  /** Päivä ilman vuotta: 28.12. · 28 Dec · 12月28日 */
  function paivays(d) {
    if (KIELI === 'en') return d.getDate() + ' ' + KUUKAUDET_EN[d.getMonth()];
    if (KIELI === 'zh') return (d.getMonth() + 1) + '月' + d.getDate() + '日';
    return d.getDate() + '.' + (d.getMonth() + 1) + '.';
  }
  function minuutit(ticks) { return _('{n} min', { n: Math.round(ticks / TICKS / 60) }); }
  var ilmoitusAjastin = null;
  function ilmoita(t, ms) {
    ilmoitusEl.textContent = t;
    ilmoitusEl.className = '';
    clearTimeout(ilmoitusAjastin);
    ilmoitusAjastin = setTimeout(function () { ilmoitusEl.className = 'piilo'; }, ms || 4000);
  }

  // ------------------------------------------------------------ diagnostiikka (koeajo)

  var Diag = {
    rivit: [],
    loki: function (laji, tiedot) {
      var r = { t: Date.now(), laji: laji, d: tiedot };
      Diag.rivit.push(r);
      if (Diag.rivit.length > 200) Diag.rivit.shift();
      if (!KOE) return;
      try {
        var x = new XMLHttpRequest();
        x.open('POST', KOE, true);
        x.setRequestHeader('Content-Type', 'text/plain');
        x.send(JSON.stringify(r));
      } catch (e) { /* koepalvelin ei vastaa: ei haittaa käyttöä */ }
    },
    kyvyt: function () {
      var v = document.createElement('video');
      var tyypit = ['application/vnd.apple.mpegurl', 'application/x-mpegURL', 'video/mp4; codecs="avc1.640028, mp4a.40.2"', 'video/mp4; codecs="hvc1.1.6.L120.90"',
        'video/mp2t', 'video/webm; codecs="vp9"', 'audio/mp4; codecs="ac-3"', 'audio/mp4; codecs="ec-3"'];
      var soi = {}, mse = {};
      for (var i = 0; i < tyypit.length; i++) {
        soi[tyypit[i]] = v.canPlayType(tyypit[i]);
        mse[tyypit[i]] = !!(window.MediaSource && window.MediaSource.isTypeSupported && window.MediaSource.isTypeSupported(tyypit[i]));
      }
      var css = {};
      var c = window.CSS && window.CSS.supports ? window.CSS.supports.bind(window.CSS) : function () { return null; };
      css.grid = c('display', 'grid'); css.muuttujat = c('--a', '0'); css.sticky = c('position', 'sticky'); css.objectFit = c('object-fit', 'cover');
      var laskuri = parseInt(muisti('kaynnistykset') || '0', 10) + 1;
      muisti('kaynnistykset', laskuri);
      var tz = {};
      try {
        if (window.tizen) {
          tz.on = true;
          tz.malli = window.tizen.systeminfo.getCapability('http://tizen.org/system/model_name');
          tz.alusta = window.tizen.systeminfo.getCapability('http://tizen.org/feature/platform.version');
        }
      } catch (e) { tz.virhe = String(e && e.message || e); }
      return {
        versio: VERSIO, lahde: LAHDE, ua: navigator.userAgent, ruutu: [window.innerWidth, window.innerHeight, window.devicePixelRatio], kaynnistyksia: laskuri,
        soi: soi, mse: mse, css: css, tizen: tz, webapis: !!window.webapis,
        promise: typeof Promise, fetch: typeof window.fetch, osoite: String(location.href).slice(0, 80), tunniste: !!token
      };
    }
  };
  window.onerror = function (viesti, tiedosto, rivi) {
    Diag.loki('virhe', { viesti: String(viesti), rivi: rivi, tiedosto: String(tiedosto || '').slice(-40) });
  };

  // ------------------------------------------------------------ rajapinta

  function kutsu(metodi, polku, runko) {
    return new Promise(function (ok, virhe) {
      var x = new XMLHttpRequest();
      x.open(metodi, BASE + polku, true);
      x.setRequestHeader('Accept', 'application/json');
      var kaytetty = token;
      if (kaytetty) x.setRequestHeader('Authorization', 'Bearer ' + kaytetty);
      // Etätoistossa toisto ja raportit kulkevat pyytäjän profiililla (vain tämän kohteen toisto).
      if (Soitin.eta && (polku === '/api/playback/report' || polku === '/api/playback/' + encodeURIComponent(Soitin.eta.itemId))) {
        x.setRequestHeader('X-Media-Etatoisto', Soitin.eta.tunniste);
      }
      if (runko) x.setRequestHeader('Content-Type', 'application/json');
      x.timeout = 30000;
      x.onload = function () {
        var js = null;
        try { js = x.responseText ? JSON.parse(x.responseText) : null; } catch (e) { js = null; }
        if (x.status >= 200 && x.status < 300) return ok(js);
        var koodi = js && js.error ? js.error : 'http_' + x.status;
        if (x.status === 401 && kaytetty && kaytetty === token && polku.indexOf('/api/laite/pariliitos') !== 0) {
          // Laite on poistettu tai tunniste vanhentunut: liitetään uudelleen. Vanhalla tunnisteella kesken jäänyt kutsu
          // (komentokanavan pitkä kysely) ei saa pudottaa juuri tehtyä uutta liitosta.
          token = null; muisti('token', null); muisti('laite', null); me = null;
          aloita();
        }
        if (x.status >= 400) Diag.loki('kutsu', { m: metodi, p: polku.split('?')[0].slice(0, 60), s: x.status, k: koodi });
        virhe({ status: x.status, koodi: koodi, data: js });
      };
      x.onerror = x.ontimeout = function () {
        Diag.loki('kutsu', { m: metodi, p: polku.split('?')[0].slice(0, 60), s: 0 });
        virhe({ status: 0, koodi: 'verkko' });
      };
      x.send(runko ? JSON.stringify(runko) : null);
    });
  }

  // Kuvat vaativat tunnisteen otsakkeessa, joten ne haetaan itse ja näytetään blob-osoitteena.
  var kuvat = { jono: [], kesken: 0, valimuisti: {}, jarjestys: [] };
  function kuva(kohde, polku, leveys) {
    if (!polku) return;
    var osoite = polku + (polku.indexOf('?') >= 0 ? '&' : '?') + 'w=' + leveys;
    if (kuvat.valimuisti[osoite]) { kohde.style.backgroundImage = 'url(' + kuvat.valimuisti[osoite] + ')'; return; }
    kuvat.jono.push({ e: kohde, u: osoite });
    // Kortti liitetään sivulle vasta kutsujan jälkeen, joten jono käsitellään seuraavalla kierroksella.
    setTimeout(kuvaJono, 0);
  }
  function kuvaJono() {
    while (kuvat.kesken < 4 && kuvat.jono.length) {
      var t = kuvat.jono.shift();
      if (!document.body.contains(t.e)) continue;
      kuvaHae(t);
    }
  }
  function kuvaHae(t) {
    kuvat.kesken++;
    var x = new XMLHttpRequest();
    x.open('GET', BASE + t.u, true);
    x.responseType = 'blob';
    if (token) x.setRequestHeader('Authorization', 'Bearer ' + token);
    x.timeout = 20000;
    x.onloadend = function () {
      kuvat.kesken--;
      if (x.status === 200 && x.response) {
        var b = URL.createObjectURL(x.response);
        kuvat.valimuisti[t.u] = b;
        kuvat.jarjestys.push(t.u);
        if (kuvat.jarjestys.length > 160) {
          var vanha = kuvat.jarjestys.shift();
          URL.revokeObjectURL(kuvat.valimuisti[vanha]);
          delete kuvat.valimuisti[vanha];
        }
        t.e.style.backgroundImage = 'url(' + b + ')';
      }
      kuvaJono();
    };
    x.send();
  }

  // ------------------------------------------------------------ kohdistus ja liikkuminen

  function kohdista(e) {
    if (!e) return;
    if (kohd && kohd !== e) { kohd.classList.remove('kohd'); if (kohd._poistui) kohd._poistui(); }
    kohd = e;
    e.classList.add('kohd');
    nakyviin(e);
    if (e._kohdistui) e._kohdistui();
    if (KOE) Diag.loki('kohdistus', { nakyma: pino.length ? pino[pino.length - 1].nimi : '', teksti: (e.getAttribute('data-nimi') || e.textContent || '').slice(0, 50) });
  }
  /** Vierivän listan näkyvä alue pystysuunnassa: oman ikkunan reunat (`_ikkuna`; voi jatkua ruudun yli) tai koko sivu.
      `_vara` = tyhjää ylös ja alas. */
  function nakyvaAlue(p) {
    if (!p._ikkuna) return [70, 1030];
    var r = p._ikkuna.getBoundingClientRect(), vara = p._vara || [4, 4];
    return [r.top + vara[0], Math.min(r.bottom, 1054) - vara[1]];
  }
  function nakyviin(e) {
    var p = e.parentNode;
    while (p && p !== document.body) {
      if (p.classList && p.classList.contains('nauha')) siirra(p, e, 'left', 'left', 'right', p._raja || [390, 1890]);
      if (p.classList && (p.classList.contains('vieri') || p.classList.contains('vierij'))) siirra(p, e, 'top', 'top', 'bottom', nakyvaAlue(p));
      p = p.parentNode;
    }
  }
  function siirra(sailio, e, ominaisuus, alku, loppu, raja) {
    var r = e.getBoundingClientRect();
    var perus = sailio._perus || 0;
    var nyt = sailio.style[ominaisuus] ? parseInt(sailio.style[ominaisuus], 10) || 0 : perus;
    if (r[loppu] > raja[1]) nyt -= Math.round(r[loppu] - raja[1]);
    else if (r[alku] < raja[0]) nyt += Math.round(raja[0] - r[alku]);
    if (nyt > perus) nyt = perus;
    sailio.style[ominaisuus] = nyt + 'px';
  }
  function nakyvat(alue) {
    var kaikki = alue.querySelectorAll('.f'), out = [];
    for (var i = 0; i < kaikki.length; i++) if (kaikki[i].offsetWidth > 0) out.push(kaikki[i]);
    return out;
  }
  /** Lähin kohdistettava elementti suunnassa. Palauttaa true, jos kohdistus siirtyi. */
  function liiku(suunta, alue) {
    if (!kohd || !document.body.contains(kohd)) { var eka = nakyvat(alue)[0]; if (eka) kohdista(eka); return !!eka; }
    var a = kohd.getBoundingClientRect();
    var ax = a.left + a.width / 2, ay = a.top + a.height / 2;
    var paras = null, parasPisteet = 1e12;
    var lista = nakyvat(alue);
    for (var i = 0; i < lista.length; i++) {
      var e = lista[i];
      if (e === kohd) continue;
      var b = e.getBoundingClientRect();
      var bx = b.left + b.width / 2, by = b.top + b.height / 2;
      var dx = bx - ax, dy = by - ay, paa, sivu, limittyy;
      if (suunta === 'vasen') { if (b.right > a.left + 4) continue; paa = a.left - b.right; sivu = Math.abs(dy); limittyy = b.bottom > a.top && b.top < a.bottom; }
      else if (suunta === 'oikea') { if (b.left < a.right - 4) continue; paa = b.left - a.right; sivu = Math.abs(dy); limittyy = b.bottom > a.top && b.top < a.bottom; }
      else if (suunta === 'ylos') { if (b.bottom > a.top + 4) continue; paa = a.top - b.bottom; sivu = Math.abs(dx); limittyy = b.right > a.left && b.left < a.right; }
      else { if (b.top < a.bottom - 4) continue; paa = b.top - a.bottom; sivu = Math.abs(dx); limittyy = b.right > a.left && b.left < a.right; }
      var pisteet = paa + (limittyy ? 0 : 3000) + sivu * (limittyy ? 0.3 : 2);
      if (pisteet < parasPisteet) { parasPisteet = pisteet; paras = e; }
    }
    if (paras) kohdista(paras);
    return !!paras;
  }
  function valittava(e, valitse, nimi) {
    e.classList.add('f');
    e._valitse = valitse;
    if (nimi) e.setAttribute('data-nimi', nimi);
    return e;
  }

  // ------------------------------------------------------------ näkymäpino

  function nayta(n, korvaa) {
    if (korvaa) pino = [];
    var edellinen = pino[pino.length - 1];
    if (edellinen) { edellinen._palaa = kohd; edellinen.el.style.display = 'none'; }
    if (kohd) kohd.classList.remove('kohd');
    pino.push(n);
    juuri.appendChild(n.el);
    kohd = null;
    if (korvaa) { var l = juuri.children; for (var i = l.length - 1; i >= 0; i--) if (l[i] !== n.el) juuri.removeChild(l[i]); }
    Diag.loki('nakyma', { nimi: n.nimi });
    if (n.avattu) n.avattu();
  }
  function takaisin() {
    if (pino.length <= 1) return false;
    var n = pino.pop();
    if (n.sulje) n.sulje();
    if (kohd) kohd.classList.remove('kohd');
    juuri.removeChild(n.el);
    var e = pino[pino.length - 1];
    e.el.style.display = '';
    kohd = null;
    if (e._palaa && document.body.contains(e._palaa)) kohdista(e._palaa);
    else liiku('alas', e.el);
    Diag.loki('nakyma', { nimi: e.nimi, paluu: true });
    if (e.palattu) e.palattu();
    return true;
  }
  function virheteksti(v) {
    if (!v) return _('Jotain meni pieleen.');
    if (v.status === 0) return _('Yhteys Deplexiin ei toimi. Tarkista television verkko.');
    if (v.koodi === 'profile_required') return _('Valitse profiili.');
    return _('Jotain meni pieleen ({koodi}).', { koodi: v.koodi });
  }

  // ------------------------------------------------------------ liittäminen

  function Liitos() {
    var n = { nimi: 'liitos', el: el('div', 'keski') };
    var koodi = el('div', 'koodi', '······');
    var ohje = el('div', 'himmea', '');
    var tilaEl = el('div', 'himmea', _('Haetaan koodia…'));
    var uusi = valittava(el('div', 'nappi', _('Uusi koodi')), function () { uusittu = 0; hae(); }, _('Uusi koodi'));
    lisaa(n.el, el('h1', null, _('Liitä televisio Deplexiin')), el('div', null, _('Avaa puhelimella tai tietokoneella')), ohje, koodi, tilaEl, uusi, kielivalinta());
    var ajastin = null, voimassa = true, uusittu = 0;
    function hae() {
      clearTimeout(ajastin);
      tilaEl.textContent = _('Haetaan koodia…');
      kutsu('POST', '/api/laite/pariliitos', { name: laitenimi() }).then(function (p) {
        koodi.textContent = p.code;
        ohje.textContent = BASE.replace('https://', '') + '/liita';
        tilaEl.textContent = _('Kirjoita koodi ja hyväksy laite. Koodi on voimassa {n} minuuttia.', { n: Math.round(p.expiresIn / 60) });
        Diag.loki('liitos', { koodi: p.code });
        kysy(p.poll, (p.interval || 3) * 1000);
      }, function (v) { tilaEl.textContent = virheteksti(v); });
    }
    function kysy(poll, vali) {
      if (!voimassa) return;
      ajastin = setTimeout(function () {
        kutsu('POST', '/api/laite/pariliitos/tila', { poll: poll }).then(function (r) {
          if (!voimassa) return;
          if (r && r.token) {
            token = r.token; muisti('token', token); muisti('laite', r.deviceId || '');
            Diag.loki('liitos', { valmis: true });
            aloita();
          } else kysy(poll, vali);
        }, function (v) {
          if (v.status === 403) tilaEl.textContent = _('Liittäminen hylättiin.');
          else if (v.status === 0) return kysy(poll, vali);
          else if (voimassa && !document.hidden && ++uusittu <= 12) hae(); // koodi vanheni: uusi koodi itsestään (enintään noin 2 tuntia)
          else tilaEl.textContent = _('Koodi vanheni.');
        });
      }, vali);
    }
    n.avattu = function () { kohdista(uusi); hae(); };
    n.sulje = function () { voimassa = false; clearTimeout(ajastin); };
    return n;
  }
  function laitenimi() {
    var malli = '';
    try { if (window.tizen) malli = window.tizen.systeminfo.getCapability('http://tizen.org/system/model_name'); } catch (e) { malli = ''; }
    return ('Samsung-TV ' + (malli || '')).replace(/\s+$/, '').slice(0, 40);
  }

  // ------------------------------------------------------------ profiilit

  function Profiilit() {
    var n = { nimi: 'profiilit', el: el('div', 'keski') };
    var rivi = el('div', 'profiilit');
    var viesti = el('div', 'himmea', '');
    lisaa(n.el, el('h1', null, _('Kuka katsoo?')), rivi, viesti, kielivalinta());
    n.avattu = function () {
      kutsu('GET', '/api/profiles').then(function (r) {
        tyhjenna(rivi);
        (r.profiles || []).forEach(function (p) {
          var k = valittava(el('div', 'profiili'), function () { valitse(p, null); }, p.name);
          var pallo = el('div', 'pallo', (p.name || '?').charAt(0).toUpperCase());
          pallo.style.background = p.avatarColor || '#d9a441';
          lisaa(k, pallo, el('div', null, p.name), el('div', 'ala', p.hasPin ? _('PIN-koodi') : (p.kind === 'child' ? _('Lapsi') : '')));
          rivi.appendChild(k);
        });
        kohd = null;
        liiku('alas', n.el);
      }, function (v) { viesti.textContent = virheteksti(v); });
    };
    function valitse(p, pin) {
      var runko = { profileId: p.id };
      if (pin) runko.pin = pin;
      kutsu('POST', '/api/session/profile', runko).then(function (m) {
        me = m;
        nayta(Paa(), true);
      }, function (v) {
        if (v.koodi === 'pin_required') nayta(Pin(p, function (koodi) { valitse(p, koodi); }));
        else if (v.koodi === 'wrong_pin') ilmoita(v.data && v.data.remaining ? _('Väärä PIN-koodi. Yrityksiä jäljellä {n}.', { n: v.data.remaining }) : _('Väärä PIN-koodi.'));
        else if (v.koodi === 'reauth_required') ilmoita(_('Pääprofiilille pitää ensin asettaa PIN-koodi selaimessa.'), 8000);
        else if (v.koodi === 'pin_locked') ilmoita(_('PIN-koodi on lukittu hetkeksi liian monen yrityksen takia.'), 6000);
        else ilmoita(virheteksti(v));
      });
    }
    return n;
  }

  function Pin(p, valmis) {
    var n = { nimi: 'pin', el: el('div', 'keski') };
    var arvo = '';
    var naytto = el('div', 'pin', '');
    var numerot = el('div', 'numerot');
    function paivita() { var s = ''; for (var i = 0; i < arvo.length; i++) s += '•'; naytto.textContent = s; }
    function lisaaNumero(d) { if (arvo.length < 6) { arvo += d; paivita(); } }
    ['1', '2', '3', '4', '5', '6', '7', '8', '9', '←', '0', 'OK'].forEach(function (m) {
      numerot.appendChild(valittava(el('div', 'nappi', m), function () {
        if (m === '←') { arvo = arvo.slice(0, -1); paivita(); }
        else if (m === 'OK') { if (arvo.length >= 4) { takaisin(); valmis(arvo); } }
        else lisaaNumero(m);
      }, 'pin ' + m));
    });
    lisaa(n.el, el('h1', null, p.name), el('div', 'himmea', _('PIN-koodi')), naytto, numerot);
    n.avattu = function () { kohdista(numerot.children[4]); };
    n.nappain = function (k) {
      if (k.length === 1 && k >= '0' && k <= '9') { lisaaNumero(k); return true; }
      return false;
    };
    return n;
  }

  // ------------------------------------------------------------ päänäkymä

  function kortti(it, leve) {
    var k = el('div', 'kortti' + (leve ? ' leve' : ''));
    var kv = el('div', 'kuva');
    var im = it.images || {};
    var polku = leve ? (im.still || im.thumb || im.backdrop || im.poster) : (im.poster || im.still || im.backdrop);
    if (it.type === 'episode' && !leve) polku = im.poster || im.still;
    kuva(kv, polku, leve ? 400 : 220);
    var ud = it.userData || {};
    if (ud.progress) { var e = el('div', 'edistys'); e.style.width = Math.round(Math.min(1, ud.progress) * 100) + '%'; kv.appendChild(e); }
    var nimi = it.type === 'episode' && it.seriesName ? it.seriesName + ': ' + it.name : it.name;
    lisaa(k, kv, el('div', 'nimi', nimi));
    return valittava(k, function () { nayta(Kohde(it.id)); }, nimi);
  }

  // ------------------------------------------------------------ kirjaston järjestys, kategoria ja ikä

  var JARJESTYKSET = [
    { id: 'name', nimi: _('Nimi'), nouseva: true, ylos: _('A–Ö'), alas: _('Ö–A') },
    { id: 'year', nimi: _('Julkaisuvuosi'), nouseva: false, ylos: _('vanhin ensin'), alas: _('uusin ensin') },
    { id: 'added', nimi: _('Lisätty'), nouseva: false, ylos: _('vanhin ensin'), alas: _('uusin ensin') },
    { id: 'rating', nimi: _('Arvio'), nouseva: false, ylos: _('heikoin ensin'), alas: _('paras ensin') },
    { id: 'length', nimi: _('Pituus'), nouseva: false, ylos: _('lyhin ensin'), alas: _('pisin ensin') }
  ];
  var KATEGORIAT = {
    'scifi-komedia': _('Scifi-komedia'), 'romanttinen-komedia': _('Romanttinen komedia'), toimintakomedia: _('Toimintakomedia'), sotadraama: _('Sotadraama'),
    kauhukomedia: _('Kauhukomedia'), animaatio: _('Animaatio'), dokumentti: _('Dokumentti'), draama: _('Draama'), fantasia: _('Fantasia'), historia: _('Historia'),
    jannitys: _('Jännitys'), kauhu: _('Kauhu'), komedia: _('Komedia'), lannen: _('Länkkäri'), lapset: _('Lapset'), musiikki: _('Musiikki'), mysteeri: _('Mysteeri'),
    perhe: _('Perhe'), rikos: _('Rikos'), romanssi: _('Romanssi'), scifi: _('Scifi'), seikkailu: _('Seikkailu'), sota: _('Sota'), toiminta: _('Toiminta'), tositv: _('Tosi-TV')
  };
  var IAT = { lapset: _('Lapset'), teinit: _('Teinit'), perhe: _('Perhe'), 'aikuisen-kanssa': _('Aikuisen kanssa'), k18: _('K-18') };
  function oletusTila() { return { sort: 'name', nouseva: true, kategoria: '', ika: '' }; }
  function jarjestys(id) { for (var i = 0; i < JARJESTYKSET.length; i++) if (JARJESTYKSET[i].id === id) return JARJESTYKSET[i]; return JARJESTYKSET[0]; }
  function suunta(t) { var j = jarjestys(t.sort); return t.nouseva ? j.ylos : j.alas; }

  /** Valintalista omana näkymänään. OK valitsee ja palaa, Takaisin palaa muuttamatta. */
  function Valinta(otsikko, lista, nykyinen, valittu) {
    var n = { nimi: 'valinta', el: el('div', 'kohde') };
    var verho = el('div', 'verho'), ikkuna = el('div', 'valintaikkuna'), vieri = el('div', 'vierij');
    vieri._ikkuna = ikkuna;
    lisaa(n.el, lisaa(verho, el('h1', null, otsikko), lisaa(ikkuna, vieri)));
    var kohdistus = null;
    lista.forEach(function (x) {
      var r = valittava(el('div', 'jakso'), function () { takaisin(); valittu(x.id); }, 'valinta ' + x.nimi);
      lisaa(r, el('span', 'vmerkki', x.id === nykyinen ? '✓' : ''), el('span', null, x.nimi), el('span', 'vohje', x.ohje || ''));
      if (x.id === nykyinen) kohdistus = r;
      vieri.appendChild(r);
    });
    n.avattu = function () { kohdista(kohdistus || vieri.children[0]); };
    return n;
  }

  /** Suoran TV:n kanavalista. */
  function piirraKanavat(v, nakyvissa, ajastimeen) {
    v.appendChild(el('div', 'himmea', _('Ladataan…')));
    function lataa(eka) {
      kutsu('GET', '/api/livetv/channels').then(function (r) {
        var lista = r.channels || [];
        Soitin.kanavat = lista;
        var kohdNro = kohd && kohd.getAttribute('data-kanava');
        tyhjenna(v);
        v._eka = null;
        // Ohjelmaopas listan ylimpänä, kuten Android TV:ssä. Kohdistus alkaa ensimmäisestä kanavasta.
        if (lista.length) {
          var o = valittava(el('div', 'kanava opasrivi'), function () { nayta(Opas(lista, 0)); }, _('Ohjelmaopas'));
          o.setAttribute('data-kanava', 'opas');
          lisaa(o, el('div', 'nro', '☰'), el('div', 'knimi', _('Ohjelmaopas')), el('div', 'nyt', _('Kaikkien kanavien ohjelmat')));
          v.appendChild(o);
          if (!eka && kohdNro === 'opas') kohdista(o);
        }
        lista.forEach(function (c) {
          var k = valittava(el('div', 'kanava'), function () { Soitin.suora(c); }, 'kanava ' + c.number + ' ' + c.name);
          k.setAttribute('data-kanava', c.id);
          var nyt = c.now ? c.now.name : '';
          lisaa(k, el('div', 'nro', c.number || ''), el('div', 'knimi', c.name), el('div', 'nyt', nyt), el('div', 'aika', c.now ? kello(c.now.start) + '–' + kello(c.now.end) : ''));
          v.appendChild(k);
          if (!v._eka) v._eka = k;
          if (!eka && kohdNro === c.id) kohdista(k);
        });
        if (!lista.length) v.appendChild(el('div', 'himmea', _('Suora TV ei ole käytössä tällä profiililla.')));
      }, function (e) { if (eka) { tyhjenna(v); v.appendChild(el('div', 'himmea', e.status === 403 ? _('Suora TV ei ole käytössä tällä profiililla.') : virheteksti(e))); } });
    }
    lataa(true);
    ajastimeen(setInterval(function () { if (!Soitin.auki && nakyvissa()) lataa(false); }, 120000));
  }

  // ------------------------------------------------------------ ohjelmaopas

  /**
   * Ohjelmaopas: kanavat riveinä, 2,5 tunnin aikaikkuna. ▲▼ kanava, ◀▶ ohjelma, OK katso. Valinta on kanava ja hetki
   * (`kohta`), ei DOM-kohdistus: vain näkyvät rivit piirretään, koska vanha televisio ei jaksa koko oppaan soluja.
   */
  function Opas(kanavat, alkuRivi) {
    var MIN = 60000, IKKUNA = 150 * MIN, PUOLI = 30 * MIN, RIVEJA = 7, LEVEYS = 1440, HAKU_H = 12, ENINTAAN = 191 * 60 * MIN;
    var n = { nimi: 'opas', el: el('div', 'opas') };
    var tiedot = el('div', 'opasTiedot'), ajat = el('div', 'opasAjat'), rivit = el('div', 'opasRivit');
    var vihje = el('div', 'opasVihje', _('▲▼ kanava · ◀▶ ohjelma · OK katso · Takaisin'));
    lisaa(n.el, tiedot, ajat, rivit, vihje);
    function puoli(t) { return Math.floor(t / PUOLI) * PUOLI; }
    var alin = puoli(Date.now()) - PUOLI, alku = puoli(Date.now()), kohta = Date.now(), rivi = alkuRivi || 0, yla = 0;
    var ohjelmat = {}, ladattu = alin, haetaan = false, virhe = false, huomio = '', ajastin = null;

    function hae() {
      if (haetaan || ladattu >= Date.now() + ENINTAAN || alku + IKKUNA + 60 * MIN <= ladattu) return;
      haetaan = true;
      var a = ladattu;
      kutsu('GET', '/api/livetv/guide?start=' + encodeURIComponent(new Date(a).toISOString()) + '&hours=' + HAKU_H).then(function (r) {
        haetaan = false; virhe = false;
        ladattu = a + HAKU_H * 60 * MIN;
        (r.programs || []).forEach(function (p) {
          var o = { id: p.id, alku: Date.parse(p.start), loppu: Date.parse(p.end), p: p };
          if (!(o.loppu > o.alku)) return;
          var l = ohjelmat[p.channelId] || (ohjelmat[p.channelId] = []);
          for (var i = 0; i < l.length; i++) if (l[i].id === o.id) return;
          l.push(o);
        });
        for (var k in ohjelmat) ohjelmat[k].sort(function (x, y) { return x.alku - y.alku; });
        piirra();
        hae();
      }, function (v) { haetaan = false; virhe = true; if (v.status !== 401) piirra(); });
    }
    function rivilla(r) { return (kanavat[r] && ohjelmat[kanavat[r].id]) || []; }
    function valittu() {
      var l = rivilla(rivi);
      for (var i = 0; i < l.length; i++) if (l[i].alku <= kohta && l[i].loppu > kohta) return l[i];
      return null;
    }
    function aseta(t) {
      kohta = Math.min(Math.max(t, alin), Date.now() + ENINTAAN);
      if (kohta < alku) alku = Math.max(alin, puoli(kohta));
      if (kohta >= alku + IKKUNA - PUOLI) alku = Math.max(alin, puoli(kohta) - PUOLI);
    }
    function sivulle(suunta) {
      var l = rivilla(rivi), v = valittu(), i, o = null;
      if (suunta > 0) {
        var raja = v ? v.loppu : kohta + 1;
        for (i = 0; i < l.length && !o; i++) if (l[i].alku >= raja) o = l[i];
        aseta(o ? o.alku : v ? v.loppu : kohta + PUOLI);
      } else {
        for (i = l.length - 1; i >= 0 && !o; i--) if (v ? l[i].loppu <= v.alku : l[i].alku < kohta) o = l[i];
        aseta(o && o.loppu > alin ? o.alku : (v ? v.alku : kohta) - PUOLI);
      }
      hae();
    }
    function paiva(t) {
      var d = new Date(t), e = new Date();
      if (d.toDateString() === e.toDateString()) return _('Tänään');
      return [_('Su'), _('Ma'), _('Ti'), _('Ke'), _('To'), _('Pe'), _('La')][d.getDay()] + ' ' + paivays(d);
    }
    function px(t) { return Math.round((t - alku) / IKKUNA * LEVEYS); }
    function piirra() {
      var nyt = Date.now(), c = kanavat[rivi], v = valittu(), i;
      tyhjenna(tiedot); tyhjenna(ajat); tyhjenna(rivit);
      var jakso = v && v.p.episodeTitle ? v.p.episodeTitle : '';
      lisaa(tiedot, el('div', 'opasKanava', (c.number ? c.number + '  ' : '') + c.name + (v ? '  ·  ' + paiva(v.alku) + ' ' + kello(v.alku) + '–' + kello(v.loppu) : '')),
        el('div', 'opasNimi', v ? v.p.name + (jakso ? ' – ' + jakso : '') : virhe ? _('Opasta ei saatu. OK yrittää uudelleen.') : haetaan ? _('Ladataan…') : _('Ei ohjelmatietoja')),
        el('div', huomio ? 'opasHuomio' : 'opasKuvaus', huomio || (v && v.p.overview) || ''));
      ajat.appendChild(el('div', 'opasPaiva', paiva(alku)));
      for (i = 0; i < 5; i++) {
        var a = el('div', 'opasAika', kello(alku + i * PUOLI));
        a.style.left = 390 + px(alku + i * PUOLI) + 'px';
        ajat.appendChild(a);
      }
      if (rivi < yla) yla = rivi;
      if (rivi >= yla + RIVEJA) yla = rivi - RIVEJA + 1;
      for (var r = yla; r < Math.min(kanavat.length, yla + RIVEJA); r++) {
        var re = el('div', 'opasRivi' + (r === rivi ? ' oma' : '')), ura = el('div', 'opasUra');
        lisaa(re, lisaa(el('div', 'opasNimike'), el('span', 'opasNro', kanavat[r].number || ''), el('span', null, kanavat[r].name)), ura);
        var l = rivilla(r), piirretty = 0;
        for (i = 0; i < l.length; i++) {
          var o = l[i];
          if (o.loppu <= alku || o.alku >= alku + IKKUNA) continue;
          var x0 = Math.max(0, px(o.alku)), x1 = Math.min(LEVEYS, px(o.loppu));
          var s = el('div', 'opasSolu' + (o.loppu <= nyt ? ' ohi' : o.alku <= nyt ? ' nyt' : '') + (r === rivi && o === v ? ' valittu' : ''), x1 - x0 > 60 ? o.p.name : '');
          s.style.left = x0 + 'px';
          s.style.width = Math.max(4, x1 - x0 - 6) + 'px';
          ura.appendChild(s);
          piirretty++;
        }
        if (!piirretty) ura.appendChild(el('div', 'opasSolu tyhja' + (r === rivi ? ' valittu' : ''), haetaan ? _('Ladataan…') : _('Ei ohjelmatietoja')));
        rivit.appendChild(re);
      }
      if (nyt > alku && nyt < alku + IKKUNA) {
        var viiva = el('div', 'opasNyt');
        viiva.style.left = 390 + px(nyt) + 'px';
        rivit.appendChild(viiva);
      }
    }
    n.nappain = function (k) {
      if (k === 'takaisin' || k === 'poistu') return false;
      huomio = '';
      if (k === 'ylos') rivi = Math.max(0, rivi - 1);
      else if (k === 'alas') rivi = Math.min(kanavat.length - 1, rivi + 1);
      else if (k === 'kanava+') rivi = Math.max(0, rivi - RIVEJA);
      else if (k === 'kanava-') rivi = Math.min(kanavat.length - 1, rivi + RIVEJA);
      else if (k === 'vasen' || k === 'kelaa-') sivulle(-1);
      else if (k === 'oikea' || k === 'kelaa+') sivulle(1);
      else if (k === 'ok') {
        var v = valittu(), nyt = Date.now();
        if (virhe) { virhe = false; hae(); }
        else if (v && v.alku > nyt) huomio = paiva(v.alku) === _('Tänään') ? _('Alkaa klo {klo}', { klo: kello(v.alku) }) : _('Alkaa {paiva} klo {klo}', { paiva: paiva(v.alku), klo: kello(v.alku) });
        else if (v && v.loppu <= nyt) huomio = _('Ohjelma on jo päättynyt');
        else { Soitin.kanavat = kanavat; Soitin.suora(kanavat[rivi]); return true; }
      } else return false;
      piirra();
      return true;
    };
    n.avattu = function () {
      piirra(); hae();
      ajastin = setInterval(function () { if (!Soitin.auki && pino[pino.length - 1] === n) piirra(); }, 60000);
    };
    // Soittimesta palatessa rivi seuraa kanavaa, jolle siellä vaihdettiin, ja opas palaa nykyhetkeen.
    n.palattu = function () {
      kanavat.forEach(function (c, i) { if (Soitin.kanava && c.id === Soitin.kanava.id) rivi = i; });
      aseta(Date.now()); piirra(); hae();
    };
    n.sulje = function () { clearInterval(ajastin); };
    return n;
  }

  function Paa() {
    var n = { nimi: 'paa', el: el('div', 'sivu') };
    var valikko = el('div', 'valikko');
    var sisalto = el('div', 'sisalto');
    lisaa(n.el, valikko, sisalto);
    lisaa(valikko, el('div', 'logo', 'Deplex'));
    var rivit = [], nykyinen = null, kanavaAjastin = null;

    function osio(nimi, avaa) {
      var r = valittava(el('div', 'rivi', nimi), function () { avaaOsio(r, true); }, 'valikko ' + nimi);
      r._avaa = avaa;
      r._kohdistui = function () { avaaOsio(r, false); };
      rivit.push(r);
      valikko.appendChild(r);
      return r;
    }
    function avaaOsio(r, siirry) {
      if (nykyinen !== r) {
        if (nykyinen) nykyinen.classList.remove('valittu');
        nykyinen = r; r.classList.add('valittu');
        clearInterval(kanavaAjastin);
        tyhjenna(sisalto);
        var v = el('div', 'vieri');
        v._perus = 50; // vieritys ei nosta otsikkoa tai painikkeita ruudun yläreunaan
        sisalto.appendChild(v);
        r._avaa(v);
      }
      if (siirry) sisaltoon();
    }
    /** Kohdistus sisältöön: kirjastossa ensimmäinen kortti (ei suodatinnapit), muuten ensimmäinen kohdistettava. */
    function sisaltoon() {
      var v = sisalto.firstChild, eka = v && v._eka && document.body.contains(v._eka) ? v._eka : nakyvat(sisalto)[0];
      if (eka) kohdista(eka);
    }

    /** Kotinäkymän rivin otsikko valitulla kielellä; lajityypin nimi ja muut tuntemattomat palvelimelta. */
    function rivinOtsikko(r) {
      var sarjoja = r.type === 'series', siemen = r.seed;
      if (r.kind === 'resume') return _('Jatka katselua');
      if (r.kind === 'nextup') return _('Seuraavaksi');
      if (r.kind === 'uutuudet') return _('Uutta sinulle');
      if (r.kind === 'sinulle') return _('Sinulle');
      if (r.kind === 'favorites') return _('Oma lista');
      if (r.kind === 'latest') return pari(_('Uusimmat'), r.title || '');
      if (r.kind === 'random') return sarjoja ? _('Satunnaisia sarjoja') : _('Satunnaisia elokuvia');
      if (r.kind === 'unplayed') return sarjoja ? _('Katsomattomia sarjoja') : _('Katsomattomia elokuvia');
      if (r.kind === 'koska' && siemen) {
        return siemen.syy === 'katsoit' ? _('Koska katsoit: {nimi}', { nimi: siemen.name }) : _('Koska tykkäsit: {nimi}', { nimi: siemen.name });
      }
      return r.title || '';
    }
    function koti(v) {
      v.appendChild(el('div', 'himmea', _('Ladataan…')));
      kutsu('GET', '/api/home').then(function (h) {
        tyhjenna(v);
        (h.rows || []).forEach(function (rivi) {
          if (!rivi.items || !rivi.items.length || rivi.libraryType === 'music') return;
          if (['resume', 'nextup', 'uutuudet', 'sinulle', 'koska', 'latest', 'favorites', 'genre', 'random', 'unplayed'].indexOf(rivi.kind) < 0) return;
          var hy = el('div', 'hylly');
          var nauha = el('div', 'nauha');
          var leve = rivi.kind === 'resume' || rivi.kind === 'nextup';
          if (leve) nauha.style.height = '320px';
          rivi.items.forEach(function (it) { if (it.mediaType !== 'Audio' && it.type !== 'album') nauha.appendChild(kortti(it, leve)); });
          if (!nauha.children.length) return;
          lisaa(hy, el('div', 'otsikko', rivinOtsikko(rivi)), nauha);
          v.appendChild(hy);
        });
        if (!v.children.length) v.appendChild(el('div', 'himmea', _('Ei vielä mitään näytettävää. Valitse vasemmalta kirjasto tai Suora TV.')));
      }, function (e) { tyhjenna(v); v.appendChild(el('div', 'himmea', virheteksti(e))); });
    }

    function kanavat(v) {
      piirraKanavat(v, function () { return pino[pino.length - 1] === n; }, function (t) { kanavaAjastin = t; });
    }

    // Järjestys, kategoria ja ikä. Valinnat säilyvät kirjastoittain, kunnes profiili vaihtuu tai sovellus käynnistyy uudelleen.
    var kirjastoTila = {};
    function kirjasto(lib) {
      return function (v) {
        var t = kirjastoTila[lib.id] || (kirjastoTila[lib.id] = oletusTila());
        var palkki = el('div', 'suodatin'), maara = el('div', 'maara', '');
        var ruudukko = el('div', 'ruudukko'), viesti = el('div', 'himmea', '');
        lisaa(v, palkki, ruudukko, viesti);
        var alku = 0, lataa = false, kierros = 0, kortit = [], tarjolla = null;

        function nappi(avain, avaa) {
          var e = valittava(el('div', 'nappi'), avaa, 'suodatin ' + avain);
          palkki.appendChild(e);
          return e;
        }
        var jNappi = nappi('järjestys', function () {
          nayta(Valinta(_('Järjestys'), JARJESTYKSET.map(function (j) {
            return { id: j.id, nimi: j.nimi + (j.id === t.sort ? ' · ' + suunta(t) : ''), ohje: j.id === t.sort ? _('OK vaihtaa suunnan') : '' };
          }), t.sort, function (id) {
            // Saman valinta uudelleen kääntää suunnan.
            if (id === t.sort) t.nouseva = !t.nouseva;
            else { t.sort = id; t.nouseva = jarjestys(id).nouseva; }
            uusiksi();
          }));
        });
        var kNappi = nappi('kategoria', function () { valitse(_('Kategoria'), 'kategoria', 'kategoriat', KATEGORIAT); });
        var iNappi = nappi('ikä', function () { valitse(_('Ikä'), 'ika', 'iat', IAT); });
        var tNappi = nappi('tyhjennä', function () {
          t = kirjastoTila[lib.id] = oletusTila();
          uusiksi();
          kohdista(jNappi);
        });
        tNappi.textContent = _('Tyhjennä');
        palkki.appendChild(maara);

        function valitse(otsikko, kentta, lista, nimet) {
          function avaa() {
            var l = [{ id: '', nimi: _('Kaikki'), ohje: String(tarjolla.total) }];
            (tarjolla[lista] || []).forEach(function (x) { if (nimet[x.id]) l.push({ id: x.id, nimi: nimet[x.id], ohje: String(x.count) }); });
            nayta(Valinta(otsikko, l, t[kentta], function (id) { t[kentta] = id; uusiksi(); }));
          }
          if (tarjolla) { avaa(); return; }
          kutsu('GET', '/api/nakyma/' + encodeURIComponent(lib.id) + '/valinnat').then(function (r) {
            tarjolla = r;
            // Vastaus voi tulla, kun katsoja on jo muualla: lista avataan vain, jos kohdistus on yhä napissa.
            if (kohd && kohd.parentNode === palkki) avaa();
          }, function (e) { ilmoita(virheteksti(e)); });
        }
        function piirraNapit() {
          jNappi.textContent = pari(_('Järjestys'), jarjestys(t.sort).nimi + ' ' + suunta(t));
          kNappi.textContent = pari(_('Kategoria'), KATEGORIAT[t.kategoria] || _('Kaikki'));
          iNappi.textContent = pari(_('Ikä'), IAT[t.ika] || _('Kaikki'));
          kNappi.classList[t.kategoria ? 'add' : 'remove']('valittu');
          iNappi.classList[t.ika ? 'add' : 'remove']('valittu');
          var oletus = t.sort === 'name' && t.nouseva && !t.kategoria && !t.ika;
          tNappi.classList[oletus ? 'add' : 'remove']('piilo');
        }
        function uusiksi() {
          kierros++;
          alku = 0; lataa = false; kortit = [];
          tyhjenna(ruudukko);
          v.style.top = '50px';
          maara.textContent = '';
          viesti.textContent = _('Ladataan…');
          piirraNapit();
          sivu();
        }
        /** Vanhan television muisti: julisteet vain ruudun lähellä (noin seitsemän riviä kumpaankin suuntaan). */
        function kuvatLahella(i) {
          for (var n = 0; n < kortit.length; n++) {
            var k = kortit[n], lahella = Math.abs(n - i) <= 42;
            if (lahella && !k.nakyy) { k.nakyy = true; kuva(k.kuva, k.polku, 220); }
            else if (!lahella && k.nakyy) { k.nakyy = false; k.kuva.style.backgroundImage = ''; }
          }
        }
        function sivu() {
          if (lataa || alku === null) return;
          lataa = true;
          var oma = kierros;
          kutsu('GET', '/api/nakyma/' + encodeURIComponent(lib.id) + '?start=' + alku + '&limit=60&sort=' + t.sort +
            '&order=' + (t.nouseva ? 'asc' : 'desc') + '&kategoria=' + t.kategoria + '&ika=' + t.ika).then(function (r) {
            if (oma !== kierros) return;
            lataa = false;
            viesti.textContent = '';
            var yksi = r.total === 1;
            maara.textContent = lib.type === 'tvshows' ? (yksi ? _('1 sarja') : _('{n} sarjaa', { n: r.total }))
              : lib.type === 'homevideos' ? (yksi ? _('1 video') : _('{n} videota', { n: r.total })) : (yksi ? _('1 elokuva') : _('{n} elokuvaa', { n: r.total }));
            (r.items || []).forEach(function (it) {
              var k = kortti(it, false), i = kortit.length, im = it.images || {};
              kortit.push({ kuva: k.querySelector('.kuva'), polku: im.poster || im.still || im.backdrop, nakyy: true });
              k._kohdistui = function () { v._indeksi = i; kuvatLahella(i); if (kortit.length - i < 14) sivu(); };
              ruudukko.appendChild(k);
            });
            alku = r.next === undefined ? null : r.next;
            v._eka = ruudukko.children[0] || null;
            if (!kortit.length && alku === null) viesti.textContent = t.kategoria || t.ika ? _('Ei osumia näillä valinnoilla.') : _('Kirjasto on tyhjä.');
            // Koko sivu voi puuttua (rajattu luettelon jälkeen): jatketaan seuraavaan.
            else if (!(r.items || []).length) sivu();
          }, function (e) { if (oma !== kierros) return; lataa = false; viesti.textContent = virheteksti(e); });
        }
        /** Takaisin ruudukon keskeltä: ensin ylös painikkeisiin. */
        v._takaisin = function () {
          if (!kohd || kohd.parentNode !== ruudukko || !(v._indeksi >= 12)) return false;
          v.style.top = '50px';
          kohdista(jNappi);
          return true;
        };
        uusiksi();
      };
    }

    function haku(v) {
      var kentta = document.createElement('input');
      kentta.type = 'text'; kentta.className = 'hakukentta'; kentta.setAttribute('placeholder', _('Kirjoita nimi'));
      var kehys = valittava(el('div', 'hakukehys'), function () { kentta.focus(); }, 'hakukenttä');
      kehys.appendChild(kentta);
      var tulokset = el('div', 'ruudukko'), viesti = el('div', 'himmea', _('Paina OK ja kirjoita.'));
      lisaa(v, kehys, viesti, tulokset);
      var ajastin = null, kierros = 0;
      function hae() {
        var q = kentta.value.replace(/^\s+|\s+$/g, ''), oma = ++kierros;
        if (q.length < 2) { tyhjenna(tulokset); viesti.textContent = _('Kirjoita vähintään kaksi merkkiä.'); return; }
        viesti.textContent = _('Haetaan…');
        kutsu('GET', '/api/search?q=' + encodeURIComponent(q)).then(function (r) {
          if (oma !== kierros) return;
          tyhjenna(tulokset);
          var n = 0;
          (r.items || []).forEach(function (it) {
            if (['movie', 'series', 'episode'].indexOf(it.type) < 0) return;
            tulokset.appendChild(kortti(it, false)); n++;
          });
          viesti.textContent = n ? '' : _('Ei tuloksia.');
        }, function (e) { if (oma === kierros) viesti.textContent = virheteksti(e); });
      }
      kentta.addEventListener('input', function () { clearTimeout(ajastin); ajastin = setTimeout(hae, 500); });
      kentta.addEventListener('blur', function () { clearTimeout(ajastin); hae(); });
    }

    function tallenteet(v) {
      v.appendChild(el('div', 'himmea', _('Ladataan…')));
      kutsu('GET', '/api/livetv/recordings').then(function (r) {
        tyhjenna(v);
        var lista = r.items || [];
        lista.forEach(function (it) {
          var k = valittava(el('div', 'kanava'), function () {
            if (it.inProgress) return ilmoita(_('Tallennus on vielä kesken.'));
            var ud = it.userData || {};
            Soitin.toista(it, ud.positionTicks > 30 * TICKS && !ud.played ? ud.positionTicks : 0);
          }, 'tallenne ' + it.name);
          var pv = it.recordedAt ? new Date(it.recordedAt) : null;
          var aika = pv && !isNaN(pv.getTime()) ? paivays(pv) + ' ' + kello(it.recordedAt) : '';
          lisaa(k, el('div', 'nro', it.inProgress ? '●' : '▶'), el('div', 'nyt', it.seriesName && it.seriesName !== it.name ? it.seriesName + ': ' + it.name : it.name),
            el('div', 'knimi', it.channelName || ''), el('div', 'aika', aika));
          v.appendChild(k);
        });
        if (!lista.length) v.appendChild(el('div', 'himmea', _('Tallenteita ei vielä ole. Tallennus ajastetaan puhelimella tai tietokoneella.')));
      }, function (e) { tyhjenna(v); v.appendChild(el('div', 'himmea', virheteksti(e))); });
    }

    function asetukset(v) {
      var prof = me && me.profile ? me.profile.name : '';
      var paivitys = LAHDE.indexOf('palvelin') === 0 ? _('päivittyy itsestään') : LAHDE.indexOf('muisti') === 0 ? _('viimeksi haettu versio') : _('asennuspaketin versio');
      lisaa(v, el('h2', null, _('Asetukset')), el('div', 'himmea', pari(_('Profiili'), prof) + ' · ' + _('Deplex kevyt {versio}', { versio: VERSIO }) + ' · ' + paivitys));
      var napit = el('div', null);
      napit.style.marginTop = '30px';
      /** Kytkin: OK vaihtaa päälle ja pois. `oletus` = arvo, kun mitään ei ole valittu. */
      function kytkin(avain, nimi, oletus) {
        var e = valittava(el('div', 'nappi', ''), function () { muisti(avain, paalla() ? '0' : '1'); piirra(); }, 'asetus ' + avain);
        function paalla() { return (muisti(avain) || oletus) === '1'; }
        function piirra() { e.textContent = pari(nimi, paalla() ? _('päällä') : _('pois')); }
        piirra();
        return e;
      }
      /** Laitteen poisto palvelimelta; `loppu` ajetaan myös, jos palvelin ei vastaa. */
      function poistaLaite(loppu) {
        var id = muisti('laite');
        Kanava.seis(false);
        if (id) kutsu('DELETE', '/api/laitteet/' + encodeURIComponent(id)).then(loppu, loppu); else loppu();
      }
      lisaa(napit, kytkin('tvteksti', _('Suoran TV:n tekstitys'), '1'), el('br'),
        kytkin('alkupaani', _('Alkuperäinen ääni (kokeilu)'), '0'), kytkin('alkupkuva', _('Alkuperäinen kuva (kokeilu)'), '0'), el('br'),
        valittava(el('div', 'nappi', _('Vaihda profiilia')), function () {
          kutsu('DELETE', '/api/session/profile').then(function () { me = null; nayta(Profiilit(), true); }, function () { nayta(Profiilit(), true); });
        }, _('Vaihda profiilia')),
        valittava(el('div', 'nappi', _('Tietoja laitteesta')), function () { nayta(Tiedot()); }, _('Tietoja laitteesta')), el('br'),
        valittava(el('div', 'nappi', _('Kirjaudu ulos tältä televisiolta')), function () {
          poistaLaite(function () { token = null; me = null; muisti('token', null); muisti('laite', null); aloita(); });
        }, _('Kirjaudu ulos tältä televisiolta')));
      if (window.MEDIA_KYSY) {
        // Yleinen paketti: palvelimen vaihto. Laite poistetaan nykyiseltä palvelimelta, sitten osoite kysytään uudelleen.
        lisaa(napit, valittava(el('div', 'nappi', _('Vaihda palvelin')), function () {
          poistaLaite(function () {
            ['token', 'laite', 'kevyt.palvelin', 'kevyt.js', 'kevyt.css', 'kevyt.tiiviste'].forEach(function (k) { muisti(k, null); });
            window.location.reload();
          });
        }, _('Vaihda palvelin')));
      }
      v.appendChild(napit);
      v.appendChild(el('div', 'himmea', _('Kokeilut: televisio toistaa äänen (AC-3) tai kuvan (HEVC) sellaisenaan ilman palvelimen muunnosta. Jos ääni tai kuva puuttuu, kytke kokeilu pois.')));
      v.appendChild(kielivalinta());
    }

    n.avattu = function () {
      osio(_('Koti'), koti);
      osio(_('Haku'), haku);
      kutsu('GET', '/api/livetv/status').then(function (s) { return s && s.enabled; }, function () { return false; }).then(function (tv) {
        if (tv) { osio(_('Suora TV'), kanavat); osio(_('Tallenteet'), tallenteet); }
        return kutsu('GET', '/api/libraries');
      }).then(function (r) {
        (r.libraries || []).forEach(function (l) { if (['movies', 'tvshows', 'homevideos'].indexOf(l.type) >= 0) osio(l.name, kirjasto(l)); });
      }, function () { /* kirjastot puuttuvat: Koti ja asetukset toimivat silti */ }).then(function () {
        osio(_('Asetukset'), asetukset);
      });
      kohdista(rivit[0]);
    };
    n.palattu = function () { if (nykyinen && nykyinen._avaa === koti) { var r = nykyinen; nykyinen = null; var palaa = kohd; avaaOsio(r, false); if (!document.body.contains(palaa)) kohdista(r); } };
    n.sulje = function () { clearInterval(kanavaAjastin); };
    n.nappain = function (k) {
      if (k === 'takaisin') {
        if (sisalto.firstChild && sisalto.firstChild._takaisin && sisalto.firstChild._takaisin()) return true;
        if (kohd && kohd.parentNode !== valikko && nykyinen) { kohdista(nykyinen); return true; }
        poistu();
        return true;
      }
      if (k === 'vasen' && kohd && kohd.parentNode !== valikko) {
        if (!liiku('vasen', sisalto) && nykyinen) kohdista(nykyinen);
        return true;
      }
      if (k === 'oikea' && kohd && kohd.parentNode === valikko) { sisaltoon(); return true; }
      if ((k === 'ylos' || k === 'alas') && kohd && kohd.parentNode === valikko) { liiku(k, valikko); return true; }
      if ((k === 'ylos' || k === 'alas' || k === 'oikea') && kohd) { liiku(k, sisalto); return true; }
      return false;
    };
    return n;
  }

  function Tiedot() {
    var n = { nimi: 'tiedot', el: el('div', 'kohde') };
    var verho = el('div', 'verho');
    var teksti = el('div', 'diag', '');
    var k = Diag.kyvyt();
    teksti.textContent = JSON.stringify(k, null, 1) + '\n\n' + _('Viimeisimmät tapahtumat') + ':\n' + Diag.rivit.slice(-12).map(function (r) { return r.laji + ' ' + JSON.stringify(r.d); }).join('\n');
    lisaa(verho, el('h2', null, _('Tietoja laitteesta')), teksti);
    n.el.appendChild(verho);
    n.avattu = function () { Diag.loki('kyvyt', k); };
    return n;
  }

  // ------------------------------------------------------------ lisämateriaalit

  var LISALAJIT = { kulissit: _('Kulissien takaa'), poistettu: _('Poistettu kohtaus'), featurette: _('Featurette'), haastattelu: _('Haastattelu'),
    kohtaus: _('Kohtaus'), lyhyt: _('Lyhytelokuva'), traileri: _('Traileri'), klippi: _('Klippi'), muu: _('Lisämateriaali') };

  function Lisat(it, lista) {
    var n = { nimi: 'lisat', el: el('div', 'kohde') };
    var verho = el('div', 'verho');
    var ikkuna = el('div', 'lisaikkuna');
    var v = el('div', 'vierij');
    var ruudukko = el('div', 'ruudukko');
    lisaa(v, ruudukko); lisaa(ikkuna, v);
    lisaa(verho, el('h1', null, it.name), el('div', 'meta', _('Lisämateriaalit')), ikkuna);
    n.el.appendChild(verho);
    var im = it.images || {};
    if (im.backdrop) kuva(n.el, im.backdrop, 1280);
    lista.forEach(function (x) { ruudukko.appendChild(lisaKortti(x)); });
    v._ikkuna = ikkuna;
    v._vara = [12, 12]; // kohdistettu kortti on muita suurempi
    n.avattu = function () { kohdista(ruudukko.firstChild); };
    return n;
  }

  function lisaKortti(x) {
    var k = el('div', 'kortti leve');
    var kv = el('div', 'kuva');
    var im = x.images || {};
    kuva(kv, im.poster || im.thumb || im.still || im.backdrop, 400);
    var ud = x.userData || {};
    if (ud.progress) { var e = el('div', 'edistys'); e.style.width = Math.round(Math.min(1, ud.progress) * 100) + '%'; kv.appendChild(e); }
    var tiedot = [];
    if (typeof x.kausi === 'number') tiedot.push(x.kausi === 0 ? _('Erikoisjaksot') : _('Kausi {n}', { n: x.kausi }));
    tiedot.push(LISALAJIT[x.laji] || _('Lisämateriaali'));
    if (x.runtimeTicks >= 30 * TICKS) tiedot.push(minuutit(x.runtimeTicks));
    lisaa(k, kv, el('div', 'nimi', x.name), el('div', 'lisatieto', tiedot.join(' · ')));
    return valittava(k, function () {
      Soitin.toista(x, ud.positionTicks > 30 * TICKS && !ud.played ? ud.positionTicks : 0);
    }, 'lisä ' + x.name);
  }

  // ------------------------------------------------------------ kohteen sivu

  function Kohde(id) {
    var n = { nimi: 'kohde', el: el('div', 'kohde') };
    var verho = el('div', 'verho');
    n.el.appendChild(verho);
    verho.appendChild(el('div', 'himmea', _('Ladataan…')));
    var kohde = null;
    // Ääni ja tekstitys voi valita ennen toistoa. undefined = profiilin oletus, tekstityksessä -1 = ei tekstitystä.
    // Valinta säilyy, kun näkymään palataan.
    var valinta = {};

    function piirra(it) {
      kohde = it;
      tyhjenna(verho);
      var im = it.images || {};
      if (im.backdrop) kuva(n.el, im.backdrop, 1280);
      var t = el('div', 'tiedot');
      var otsikko = it.type === 'episode' && it.seriesName ? it.seriesName : it.name;
      var meta = [];
      if (it.type === 'episode') meta.push(pari(jaksonPaikka(it, 'Kausi {k}, jakso {j}'), it.name));
      if (it.year) meta.push(it.year);
      if (it.runtimeTicks) meta.push(minuutit(it.runtimeTicks));
      if (it.officialRating) meta.push(it.officialRating);
      if (it.genres && it.genres.length) meta.push(it.genres.slice(0, 3).join(', '));
      lisaa(t, el('h1', null, otsikko), el('div', 'meta', meta.join(' · ')), el('div', 'kuvaus', it.overview || ''));
      verho.appendChild(t);
      if (it.type === 'series') {
        var sa = arviot(it);
        if (sa) { verho.appendChild(sa); lisamateriaalit(it, sa); puuttuvat(it, sa); }
        return sarja(it);
      }
      var napit = el('div', null);
      var ud = it.userData || {};
      var kohta = ud.positionTicks || 0;
      if (kohta > 30 * TICKS) {
        napit.appendChild(valittava(el('div', 'nappi', _('Jatka kohdasta {aika}', { aika: kesto(kohta / TICKS) })), function () { Soitin.toista(it, kohta, toistoValinta()); }, 'Jatka'));
        napit.appendChild(valittava(el('div', 'nappi', _('Alusta')), function () { Soitin.toista(it, 0, toistoValinta()); }, _('Alusta')));
      } else {
        napit.appendChild(valittava(el('div', 'nappi', _('Toista')), function () { Soitin.toista(it, 0, toistoValinta()); }, _('Toista')));
      }
      verho.appendChild(napit);
      raitaValinnat(it, verho);
      if (it.type === 'movie') lisamateriaalit(it, napit);
      var ar = arviot(it);
      if (ar) verho.appendChild(ar);
      kohdista(napit.firstChild);
    }

    function toistoValinta() {
      var l = {};
      if (valinta.aani !== undefined) l.audioIndex = valinta.aani;
      if (valinta.teksti !== undefined) l.subtitleIndex = valinta.teksti;
      return l;
    }

    // "Ääni: Oletus" ja "Tekstitys: Oletus" omalla rivillään; OK vaihtaa seuraavaan vaihtoehtoon (kiertää).
    function raitaValinnat(it, minne) {
      var m = it.media || {};
      var aanet = (m.audio || []).filter(function (a) { return typeof a.index === 'number'; });
      var tekstit = (m.subtitles || []).filter(function (x) { return typeof x.index === 'number'; });
      if (aanet.length < 2 && !tekstit.length) return;
      var rivi = el('div', null);
      function nappi(otsikko, vaihtoehdot, avain) {
        var e = el('div', 'nappi', '');
        function paivita() {
          var nimi = _('Oletus');
          vaihtoehdot.forEach(function (v) { if (v[0] === valinta[avain]) nimi = v[1]; });
          e.textContent = pari(otsikko, nimi);
        }
        paivita();
        rivi.appendChild(valittava(e, function () {
          var n = 0;
          vaihtoehdot.forEach(function (v, i) { if (v[0] === valinta[avain]) n = i; });
          valinta[avain] = vaihtoehdot[(n + 1) % vaihtoehdot.length][0];
          paivita();
        }, otsikko));
      }
      function kieli(r) { var n = r.title || r.language || _('Raita {n}', { n: r.index }); return r.forced ? _('{nimi} (pakotettu)', { nimi: n }) : n; }
      if (aanet.length > 1) {
        nappi(_('Ääni'), [[undefined, _('Oletus')]].concat(aanet.map(function (a) { return [a.index, kieli(a)]; })), 'aani');
      }
      if (tekstit.length) {
        nappi(_('Tekstitys'), [[undefined, _('Oletus')], [-1, _('Ei tekstitystä')]].concat(tekstit.map(function (x) { return [x.index, kieli(x)]; })), 'teksti');
      }
      minne.appendChild(rivi);
    }

    // Kirjaston lisämateriaalit omaan näkymäänsä (YouTube-videoita kevyt ei avaa). Nappi tulee olemassa olevalle
    // riville, jottei sivun asettelu muutu. Virhe: ei nappia.
    function lisamateriaalit(it, rivi) {
      kutsu('GET', '/api/items/' + encodeURIComponent(it.id) + '/lisamateriaalit').then(function (r) {
        var l = (r && r.kirjasto) || [];
        if (!l.length || kohde !== it || !document.body.contains(rivi)) return;
        rivi.appendChild(valittava(el('div', 'nappi', _('Lisämateriaalit ({n})', { n: l.length })), function () { nayta(Lisat(it, l)); }, _('Lisämateriaalit')));
      }, function () { /* ei lisämateriaaleja */ });
    }

    // Sarjan puuttuvat jaksot (Sonarr). Nappi samalle riville: "Pyydä puuttuvat jaksot (N)"; pyynnön jälkeen tai jos
    // haku on jo käynnissä, sama nappi kertoo tilan. Ei puuttuvia: ei nappia.
    function puuttuvat(it, rivi) {
      kutsu('GET', '/api/shows/' + encodeURIComponent(it.id) + '/puuttuvat').then(function (r) {
        var n = r && r.tuettu && r.puuttuvat ? r.puuttuvat.length : 0;
        if (!n || kohde !== it || !document.body.contains(rivi)) return;
        var pyydetty = !!r.pyydetty, kaynnissa = false;
        var nappi = el('div', 'nappi', pyydetty ? _('Pyydetty, jaksoja haetaan') : r.voiPyytaa ? _('Pyydä puuttuvat jaksot ({n})', { n: n }) : n === 1 ? _('1 jakso puuttuu') : _('{n} jaksoa puuttuu', { n: n }));
        rivi.appendChild(valittava(nappi, function () {
          if (pyydetty || kaynnissa || !r.voiPyytaa) return;
          kaynnissa = true;
          kutsu('POST', '/api/shows/' + encodeURIComponent(it.id) + '/puuttuvat', {}).then(function () {
            pyydetty = true; nappi.textContent = _('Pyydetty, jaksoja haetaan');
          }, function (e) {
            kaynnissa = false;
            if (e && e.status === 429) { pyydetty = true; nappi.textContent = _('Pyydetty, jaksoja haetaan'); }
            else nappi.textContent = _('Pyyntö ei onnistunut, yritä uudelleen');
          });
        }, 'puuttuvat jaksot'));
      }, function () { /* virhe: ei nappia */ });
    }

    // Oma arvio. Sama painike uudelleen poistaa arvion. Kun palvelin ei lähetä kenttää, painikkeita ei ole.
    function arviot(it) {
      if (!it.hasOwnProperty('omaArvio')) return null;
      var rivi = el('div', 'arviot');
      var nykyinen = it.omaArvio;
      var napit = [];
      function paivita() {
        napit.forEach(function (b) {
          var valittu = b._arvo === nykyinen;
          b.textContent = (valittu ? '✓ ' : '') + b._nimi;
          if (valittu) b.classList.add('valittu'); else b.classList.remove('valittu');
        });
      }
      [[-1, _('Ei minun juttuni')], [1, _('Pidin')], [2, _('Rakastin')]].forEach(function (v) {
        var b = valittava(el('div', 'nappi', v[1]), function () {
          var vanha = nykyinen;
          nykyinen = nykyinen === v[0] ? null : v[0];
          paivita();
          kutsu('PUT', '/api/me/arvio', { itemId: it.id, arvo: nykyinen }).then(function () { it.omaArvio = nykyinen; }, function () { nykyinen = vanha; paivita(); });
        }, 'arvio ' + v[1]);
        b._arvo = v[0];
        b._nimi = v[1];
        napit.push(b);
        rivi.appendChild(b);
      });
      paivita();
      return rivi;
    }

    function sarja(it) {
      var kaudet = el('div', 'kaudet nauha');
      // Sarjan ja kauden ääni ja tekstitys (kielenä); OK kiertää vaihtoehdot. Jakson oma valinta: "Ääni ja tekstitys"
      // -painike jaksorivin oikealla avaa jakson sivun.
      var valintaRivi = el('div', 'kieliRivi');
      var laatikko = el('div', 'jaksot');
      var lista = el('div', 'vierij');
      lista._ikkuna = laatikko;
      kaudet._raja = [110, 1860]; // pitkän sarjan kaudet vierivät sivusuunnassa
      laatikko.appendChild(lista);
      lisaa(verho, valintaRivi, kaudet, laatikko);
      var sarjaVal = {}, kausiVal = {}, kausiNyt = null, kausiNappi = null, kausiaMonta = false, mallijakso = null;
      function lisatJaksolle() {
        var kv = (kausiNyt && kausiVal[kausiNyt.id]) || {};
        var l = {};
        var a = kv.aani !== undefined ? kv.aani : sarjaVal.aani;
        var t = kv.teksti !== undefined ? kv.teksti : sarjaVal.teksti;
        if (a) l.aaniKieli = a;
        if (t) l.tekstiKieli = t;
        return l;
      }
      function kiertoNappi(otsikko, vaihtoehdot, olio, avain, oletus) {
        var e = el('div', 'nappi', '');
        function paivita() {
          var nimi = oletus;
          vaihtoehdot.forEach(function (v) { if (v[0] === olio[avain]) nimi = v[1]; });
          e.textContent = pari(otsikko, nimi);
        }
        paivita();
        return valittava(e, function () {
          var n = 0;
          vaihtoehdot.forEach(function (v, i) { if (v[0] === olio[avain]) n = i; });
          olio[avain] = vaihtoehdot[(n + 1) % vaihtoehdot.length][0];
          paivita();
          if (olio === sarjaVal) piirraValinnat(true);
        }, otsikko);
      }
      function piirraValinnat(sailytaKohdistus) {
        var m = mallijakso && mallijakso.media;
        var aanet = kieliValinnat(m, 'audio'), tekstit = kieliValinnat(m, 'subtitles');
        var vanha = sailytaKohdistus && kohd && kohd.parentNode === valintaRivi ? Array.prototype.indexOf.call(valintaRivi.children, kohd) : -1;
        tyhjenna(valintaRivi);
        if (aanet.length < 2 && !tekstit.length) return;
        var tOpt = [[undefined, _('Oletus')], ['ei', _('Ei tekstitystä')]].concat(tekstit);
        if (aanet.length > 1) valintaRivi.appendChild(kiertoNappi(_('Sarjan ääni'), [[undefined, _('Oletus')]].concat(aanet), sarjaVal, 'aani', _('Oletus')));
        if (tekstit.length) valintaRivi.appendChild(kiertoNappi(_('Sarjan tekstitys'), tOpt, sarjaVal, 'teksti', _('Oletus')));
        if (kausiaMonta && kausiNyt) {
          var kv = kausiVal[kausiNyt.id] || (kausiVal[kausiNyt.id] = {});
          var kuten = function (v) { return v ? _('kuten sarjassa') : _('Oletus'); };
          var tOptK = [[undefined, kuten(sarjaVal.teksti)], ['ei', _('Ei tekstitystä')]].concat(tekstit);
          if (aanet.length > 1) valintaRivi.appendChild(kiertoNappi(_('Kauden ääni'), [[undefined, kuten(sarjaVal.aani)]].concat(aanet), kv, 'aani', kuten(sarjaVal.aani)));
          if (tekstit.length) valintaRivi.appendChild(kiertoNappi(_('Kauden tekstitys'), tOptK, kv, 'teksti', kuten(sarjaVal.teksti)));
        }
        if (vanha >= 0 && valintaRivi.children[vanha]) kohdista(valintaRivi.children[vanha]);
      }
      function jaksot(kausi) {
        kausiNyt = kausi;
        tyhjenna(lista); lista.style.top = '0px';
        kutsu('GET', '/api/shows/' + encodeURIComponent(it.id) + '/episodes?seasonId=' + encodeURIComponent(kausi.id)).then(function (r) {
          if (kausiNyt !== kausi) return; // kausia selataan nopeasti: vain viimeksi avatun kauden jaksot listaan
          var eka = (r.items || [])[0];
          if (eka) kutsu('GET', '/api/items/' + encodeURIComponent(eka.id)).then(function (d) { if (kausiNyt === kausi) { mallijakso = d; piirraValinnat(false); } }, function () {});
          (r.items || []).forEach(function (j) {
            var ud = j.userData || {};
            var merkki = ud.played ? '✓ ' : (ud.positionTicks > 30 * TICKS ? '▶ ' : '');
            var rivi = el('div', 'jaksorivi');
            rivi.appendChild(valittava(el('div', 'jakso', merkki + (j.indexNumber ? j.indexNumber + '. ' : '') + j.name), function () {
              Soitin.toista(j, ud.positionTicks > 30 * TICKS && !ud.played ? ud.positionTicks : 0, lisatJaksolle());
            }, 'jakso ' + j.name));
            rivi.appendChild(valittava(el('div', 'jakso jaksovalinta', _('Ääni ja tekstitys')), function () { nayta(Kohde(j.id)); }, 'jakson ääni ja tekstitys ' + j.name));
            lista.appendChild(rivi);
          });
        }, function (e) { if (kausiNyt === kausi) lista.appendChild(el('div', 'himmea', virheteksti(e))); });
      }
      // Kausilta alas aina ensimmäiseen jaksoon ja sieltä ylös avoimeen kauteen (lähin nappi voisi olla toinen kausi).
      n.nappain = function (k) {
        var rivi = kohd && kohd.parentNode, eka = lista.querySelector('.jaksorivi .f');
        if (k === 'alas' && rivi === kaudet && eka) { kohdista(eka); return true; }
        if (k === 'ylos' && eka && rivi === eka.parentNode && kausiNappi) { kohdista(kausiNappi); return true; }
        return false;
      };
      kutsu('GET', '/api/shows/' + encodeURIComponent(it.id) + '/seasons').then(function (r) {
        var ks = r.items || [];
        kausiaMonta = ks.length > 1;
        ks.forEach(function (k, i) {
          var nappi = valittava(el('div', 'nappi', k.name), function () { jaksot(k); }, 'kausi ' + k.name);
          nappi._kohdistui = function () { if (kausiNappi === nappi) return; kausiNappi = nappi; jaksot(k); };
          kaudet.appendChild(nappi);
          if (i === 0) kohdista(nappi);
        });
        if (!ks.length) verho.appendChild(el('div', 'himmea', _('Ei jaksoja.')));
      }, function (e) { verho.appendChild(el('div', 'himmea', virheteksti(e))); });
    }

    n.avattu = function () { kutsu('GET', '/api/items/' + encodeURIComponent(id)).then(piirra, function (e) { tyhjenna(verho); verho.appendChild(el('div', 'himmea', virheteksti(e))); }); };
    n.palattu = function () { if (kohde && kohde.type !== 'series') kutsu('GET', '/api/items/' + encodeURIComponent(id)).then(piirra, function () {}); };
    return n;
  }

  // ------------------------------------------------------------ soitin

  /** Tekstitysten järjestys: käyttöliittymän kieli ensin, sitten kotimaan kielet (suomi ja saamet) tai englanti. */
  var KIELIJARJ = [KIELI].concat(KIELI === 'fi' || KIELI === 'se' ? ['fi', 'se', 'smn', 'sms', 'sv', 'en'] : ['en']).map(function (k) { return KIELET[k]; });
  function kieliJarjestys(k) { var i = KIELIJARJ.indexOf(KIELET[String(k || '').toLowerCase()]); return i < 0 ? 99 : i; }
  /** Ääniraidan nimi: kieli ja kanavamäärä; tuntemattomalle palvelimen antama nimi. */
  function aaniNimi(t) {
    var k = KIELET[String(t.language || '').toLowerCase()];
    if (!k) return t.title || t.language || _('Raita {n}', { n: t.index });
    var ch = t.channels === 6 ? ' 5.1' : t.channels === 8 ? ' 7.1' : t.channels === 2 ? ' stereo' : '';
    return aanenLaji(k + ch, t.kind);
  }

  function aanenLaji(nimi, laji) {
    return laji === 'descriptive' ? _('{nimi} (kuvailutulkkaus)', { nimi: nimi }) : laji === 'commentary' ? _('{nimi} (kommenttiraita)', { nimi: nimi }) : nimi;
  }
  /** "Kausi 1, jakso 2" tai "K1 J2"; puuttuva numero näkyy kysymysmerkkinä. */
  function jaksonPaikka(it, pohja) {
    function nro(x) { return typeof x === 'number' ? x : '?'; }
    return _(pohja, { k: nro(it.seasonNumber), j: nro(it.indexNumber) });
  }

  // Sarjan ja kauden ääni ja tekstitys valitaan kielenä (raitojen numerot vaihtelevat jaksoittain), jakson oma valinta
  // raitana. Kuvailutulkkaus ja kommenttiraita erotetaan ("fin:descriptive").
  function kieliKoodi(l) {
    var k = String(l || '').replace(/^\s+|\s+$/g, '').toLowerCase();
    return k && k !== 'und' ? k : null;
  }
  function aaniAvain(a) {
    var k = kieliKoodi(a.language);
    if (!k) return null;
    return a.kind === 'descriptive' || a.kind === 'commentary' ? k + ':' + a.kind : k;
  }
  /** [[avain, nimi], …] median äänille tai tekstityksille, ensimmäinen raita kustakin kielestä. */
  function kieliValinnat(media, laji) {
    var out = [], nahty = {};
    ((media && media[laji]) || []).forEach(function (r) {
      if (typeof r.index !== 'number') return;
      var a = laji === 'audio' ? aaniAvain(r) : kieliKoodi(r.language);
      if (!a || nahty[a]) return;
      nahty[a] = true;
      out.push([a, kieliAvainNimi(a)]);
    });
    return out;
  }
  function kieliAvainNimi(a) {
    var o = a.split(':');
    return aanenLaji(KIELET[o[0]] || o[0], o[1]);
  }
  /** Kieli → tämän jakson raita; tekstityksessä 'ei' → -1, pakottamaton ensin; puuttuva → undefined (oletus). */
  function ratkaiseKieli(media, laji, avain) {
    if (!avain) return undefined;
    if (laji === 'subtitles' && avain === 'ei') return -1;
    var osuma, varalla;
    ((media && media[laji]) || []).forEach(function (r) {
      if (typeof r.index !== 'number') return;
      var a = laji === 'audio' ? aaniAvain(r) : kieliKoodi(r.language);
      if (a !== avain) return;
      if (laji === 'subtitles' && r.forced) { if (varalla === undefined) varalla = r.index; return; }
      if (osuma === undefined) osuma = r.index;
    });
    return osuma !== undefined ? osuma : varalla;
  }

  /** Tekstitysraidan nimi katsojalle: kieli; tuntemattomalle kielelle palvelimen antama nimi. */
  function kieliNimi(s) {
    var k = KIELET[String(s.language || '').toLowerCase()];
    if (k) return s.kind === 'burn' ? _('{nimi} (kuvaan piirretty)', { nimi: k }) : k;
    return s.title || s.language || _('Raita {n}', { n: s.index });
  }

  // Laadun lasku kesken toiston, kun yhteys on hidas. Laukaisu: kaksi latauspysähdystä kahden minuutin sisällä tai yksi
  // yli 8 sekunnin pysähdys; kelauksen jälkeinen lataus ja toiston alku eivät laske. Uusi toisto pienemmällä tasolla
  // samasta kohdasta samoilla raidoilla. Laatu ei nouse kesken toiston. Kodin ulkopuolella seuraava toisto aloittaa
  // samalla tasolla 6 tunnin ajan (sitten taas palvelimen automaattinen).
  var LAATU_ALAS = { original: '1080p', '1080p': '720p', '720p': '480p' };
  var Laatu = {
    pysahdykset: [], alku: 0, ajastin: null, kelattu: 0,
    nollaa: function () { Laatu.pysahdykset = []; Laatu.alku = 0; clearTimeout(Laatu.ajastin); Laatu.ajastin = null; },
    aloitus: function (lisat) {
      if (lisat && lisat.laatu) return lisat.laatu;
      try {
        var m = JSON.parse(muisti('laatu') || 'null');
        if (m && LAATU_ALAS.hasOwnProperty(m.taso) === false && m.taso !== '480p') return null;
        if (m && Date.now() - m.aika < 6 * 3600000) return m.taso;
      } catch (e) { /* vanha tai rikkinäinen arvo */ }
      return null;
    },
    odottaa: function () {
      if (Soitin.suoraTila || !Soitin.toistui || !Soitin.pb || Date.now() - Laatu.kelattu < 4000 || Laatu.alku) return;
      Laatu.alku = Date.now();
      clearTimeout(Laatu.ajastin);
      var g = Soitin.sukupolvi;
      Laatu.ajastin = setTimeout(function () { if (g === Soitin.sukupolvi && Laatu.alku) Laatu.laske('yli 8 s pysähdys'); }, 8000);
    },
    jatkuu: function () {
      if (!Laatu.alku) return;
      clearTimeout(Laatu.ajastin);
      var nyt = Date.now();
      Laatu.alku = 0;
      Laatu.pysahdykset = Laatu.pysahdykset.filter(function (t) { return nyt - t < 120000; });
      Laatu.pysahdykset.push(nyt);
      if (Laatu.pysahdykset.length >= 2) Laatu.laske('2 pysähdystä 2 min sisällä');
    },
    laske: function (syy) {
      var pb = Soitin.pb, it = Soitin.kohde;
      Laatu.nollaa();
      if (!pb || !it || Soitin.suoraTila) return;
      var nyt = pb.quality && pb.quality.applied;
      // 0.44.0: palvelin jättää väliin tasot, jotka eivät vähentäisi siirrettävää dataa.
      var uusi = pb.quality && pb.quality.lower !== undefined ? pb.quality.lower : LAATU_ALAS[nyt];
      Diag.loki('laatu', { mista: nyt || null, mihin: uusi || null, syy: syy });
      if (!uusi) return;
      var lisat = Soitin.samaToisto({ laatu: uusi, laatuLaski: { mista: nyt, mihin: uusi, syy: syy } });
      if (pb.quality && pb.quality.remote) muisti('laatu', JSON.stringify({ taso: uusi, aika: Date.now() }));
      ilmoita(_('Yhteys on hidas: laatu {taso}', { taso: uusi }), 4000);
      Soitin.toista(it, Math.round((video.currentTime || Soitin.odottavaKohta || 0) * TICKS), lisat);
    }
  };

  var Soitin = {
    auki: false, suoraTila: false, pb: null, kohde: null, kanava: null, kanavat: [], osdAjastin: null, raportti: null, haku: null, hakuAjastin: null,
    odottavaKohta: 0, lista: null, sukupolvi: 0, eta: null,

    piirra: function () {
      tyhjenna(soitinEl);
      var yla = el('div', 'yla'), ala = el('div', 'ala');
      Soitin.otsikko = el('div', 'otsikko', ''); Soitin.alaots = el('div', 'alaots', '');
      Soitin.tilaEl = el('div', 'tila', _('Avataan…'));
      Soitin.jana = el('div', 'jana'); Soitin.tay = el('div', 'tay'); Soitin.jana.appendChild(Soitin.tay);
      Soitin.ajatV = el('span', null, ''); Soitin.ajatO = el('span', null, '');
      var ajat = el('div', 'ajat'); lisaa(ajat, Soitin.ajatV, Soitin.ajatO);
      Soitin.vihje = el('div', 'himmea', '');
      lisaa(yla, Soitin.otsikko, Soitin.alaots);
      lisaa(ala, Soitin.jana, ajat, Soitin.vihje);
      lisaa(soitinEl, yla, Soitin.tilaEl, ala);
    },
    avaa: function () {
      Soitin.auki = true; Soitin.sukupolvi++;
      document.body.classList.add('toisto');
      soitinEl.className = '';
      Soitin.piirra();
      Soitin.osd(true);
    },
    osd: function (pysyva) {
      soitinEl.classList.remove('osdpois');
      clearTimeout(Soitin.osdAjastin);
      if (!pysyva) Soitin.osdAjastin = setTimeout(function () { if (!video.paused && !Soitin.lista) soitinEl.classList.add('osdpois'); }, 5000);
    },
    virhe: function (t) { Soitin.tilaEl.textContent = t; Soitin.osd(true); Diag.loki('toistovirhe', { t: t }); },

    /** Uudelleen avattava toisto (raidan vaihto, laadun lasku, virhe): katsojan omat valinnat, etätoisto, jo laskettu
        laatu ja varma muoto säilyvät. Muut raidat valitsee palvelin kuten ensimmäisellä kerralla. */
    samaToisto: function (uudet) {
      var l = Soitin.lisat || {};
      uudet.kieliRatkaistu = true;
      if (Soitin.eta) uudet.eta = Soitin.eta;
      if (uudet.audioIndex === undefined && l.audioIndex !== undefined) uudet.audioIndex = l.audioIndex;
      if (uudet.subtitleIndex === undefined && Soitin.tekstiOma !== undefined) uudet.subtitleIndex = Soitin.tekstiOma;
      ['laatu', 'varma', 'aaniKieli', 'tekstiKieli'].forEach(function (k) { if (l[k] && !uudet[k]) uudet[k] = l[k]; });
      return uudet;
    },
    toista: function (it, kohtaTicks, lisat) {
      // Sarjan tai kauden kieli → tämän jakson raita (jakson tiedot haetaan ensin).
      if (lisat && (lisat.aaniKieli || lisat.tekstiKieli) && !lisat.kieliRatkaistu) {
        var kl = {}, avain;
        for (avain in lisat) if (lisat.hasOwnProperty(avain)) kl[avain] = lisat[avain];
        kl.kieliRatkaistu = true;
        // Haun aikana voi painaa Takaisin tai OK:n uudelleen: toisto alkaa vain, jos tilanne on sama kuin pyydettäessä.
        var nakyma = pino[pino.length - 1], g0 = Soitin.sukupolvi;
        var alkuun = function () { if (pino[pino.length - 1] === nakyma && Soitin.sukupolvi === g0) Soitin.toista(it, kohtaTicks, kl); };
        kutsu('GET', '/api/items/' + encodeURIComponent(it.id)).then(function (d) {
          var a = ratkaiseKieli(d && d.media, 'audio', kl.aaniKieli);
          var t = ratkaiseKieli(d && d.media, 'subtitles', kl.tekstiKieli);
          if (kl.audioIndex === undefined && a !== undefined) kl.audioIndex = a;
          if (kl.subtitleIndex === undefined && t !== undefined) kl.subtitleIndex = t;
          alkuun();
        }, alkuun);
        return;
      }
      // Etätoisto jatkuu raidan vaihdossa (sama etätoisto); muu toisto päättää sen.
      var eta = lisat && lisat.eta ? lisat.eta : null;
      Soitin.pysayta(true, !!(eta && Soitin.eta && Soitin.eta.id === eta.id));
      Soitin.eta = eta;
      Soitin.avaa();
      Soitin.suoraTila = false; Soitin.kohde = it; Soitin.pb = null;
      Soitin.otsikko.textContent = it.type === 'episode' && it.seriesName ? it.seriesName : it.name;
      Soitin.alaots.textContent = it.type === 'episode' ? jaksonPaikka(it, 'K{k} J{j}') + ' · ' + it.name : (it.year || '');
      Soitin.vihje.textContent = (eta ? pari(_('Puhelimesta'), eta.pyytaja) + ' · ' : '') + _('OK: tauko · ◀ ▶: siirry · ▲ ▼: tekstitys ja ääni · Takaisin: lopeta');
      var g = Soitin.sukupolvi;
      var varma = !!(lisat && lisat.varma);
      Soitin.lisat = lisat || {};
      Soitin.tekstiOma = Soitin.lisat.subtitleIndex; // katsojan oma tekstitysvalinta; undefined = palvelimen oletus
      Soitin.kokeilu = !varma && kokeilu();
      Soitin.toistui = false;
      Soitin.seuraava = null;
      Soitin.kohtaukset = null;
      // Tekstityksen ajoitus, laitekohtainen ja kohdekohtainen (ms, + = myöhemmin).
      Soitin.tekstiSiirto = Math.max(-60000, Math.min(60000, parseInt(muisti('tekstisiirto.' + it.id), 10) || 0));
      var runko = { caps: kyvyt(varma), startTicks: Math.round(kohtaTicks || 0) };
      // Laatu, jos se on laskettu (kesken toiston tai edellisessä toistossa kodin ulkopuolella).
      var laatu = Laatu.aloitus(lisat);
      if (laatu) runko.quality = laatu;
      Laatu.nollaa();
      if (lisat && lisat.subtitleIndex !== undefined) runko.subtitleIndex = lisat.subtitleIndex;
      if (lisat && lisat.audioIndex !== undefined) runko.audioIndex = lisat.audioIndex;
      kutsu('POST', '/api/playback/' + encodeURIComponent(it.id), runko).then(function (pb) {
        if (g !== Soitin.sukupolvi) return;
        Soitin.pb = pb;
        Soitin.tekstiValinta = lisat && lisat.subtitleIndex !== undefined ? lisat.subtitleIndex : (typeof pb.defaultSubtitleIndex === 'number' ? pb.defaultSubtitleIndex : -1);
        Soitin.aaniValinta = lisat && lisat.audioIndex !== undefined ? lisat.audioIndex : (typeof pb.defaultAudioIndex === 'number' ? pb.defaultAudioIndex : null);
        Soitin.odottavaKohta = (kohtaTicks || 0) / TICKS;
        Diag.loki('toisto', { laji: pb.kind, tapa: pb.playMethod, sailio: pb.container, syyt: pb.transcodeReasons });
        Soitin.lataa(BASE + pb.url);
        if (!(lisat && lisat.subtitleIndex !== undefined) && typeof pb.defaultSubtitleIndex === 'number' && pb.defaultSubtitleIndex >= 0) {
          // Palvelimen valitsema oletustekstitys (profiilin kieli): tekstiraita liitetään suoraan.
          (pb.subtitles || []).forEach(function (t) { if (t.index === pb.defaultSubtitleIndex && t.kind === 'text' && t.url) Soitin.liitaTeksti(t); });
        }
        if (!eta) Soitin.haeKohtaukset(it, pb, g);
        Soitin.raportoi('start');
        clearInterval(Soitin.raportti);
        Soitin.raportti = setInterval(function () { Soitin.raportoi('progress'); }, 10000);
      }, function (v) { if (g === Soitin.sukupolvi) Soitin.virhe(v.status === 403 && eta ? _('Puhelimen toisto ei enää ole voimassa. Lähetä uudelleen.') : v.koodi === 'rating_blocked' ? _('Ikäraja estää toiston tällä profiililla.') : _('Toisto ei alkanut. {syy}', { syy: virheteksti(v) })); });
    },

    suora: function (kanava, ilmanTekstia) {
      Soitin.pysayta(true);
      Soitin.avaa();
      Soitin.suoraTila = true; Soitin.kanava = kanava; Soitin.kohde = null; Soitin.pb = null;
      Soitin.otsikko.textContent = (kanava.number ? kanava.number + '  ' : '') + kanava.name;
      Soitin.alaots.textContent = kanava.now ? kanava.now.name + '  ' + kello(kanava.now.start) + '–' + kello(kanava.now.end) : '';
      Soitin.jana.style.visibility = 'hidden';
      Soitin.ajatV.textContent = ''; Soitin.ajatO.textContent = '';
      Soitin.vihje.textContent = _('▲ ▼: vaihda kanavaa · Takaisin: lopeta');
      var g = Soitin.sukupolvi;
      var haluaa = !ilmanTekstia && muisti('tvteksti') !== '0';
      kutsu('POST', '/api/livetv/play/' + encodeURIComponent(kanava.id), { caps: kyvyt(true), subtitles: haluaa }).then(function (pb) {
        if (g !== Soitin.sukupolvi) { Soitin.vapauta(pb); return; }
        Soitin.pb = pb;
        Soitin.odottavaKohta = 0;
        if (pb.subtitles && pb.subtitles.available) Soitin.vihje.textContent = pb.subtitles.on ? _('▲ ▼: vaihda kanavaa · OK: tekstitys pois · Takaisin: lopeta') : _('▲ ▼: vaihda kanavaa · OK: tekstitys päälle · Takaisin: lopeta');
        Diag.loki('suora', { kanava: kanava.name, tila: pb.mode, teksti: pb.subtitles || null });
        Soitin.lataa(BASE + pb.url);
      }, function (v) {
        if (g !== Soitin.sukupolvi) return;
        Soitin.virhe(v.status === 429 ? _('Kaikki antennikanavien paikat ovat käytössä. Kokeile hetken päästä.') : _('Kanava ei auennut. {syy}', { syy: virheteksti(v) }));
      });
    },

    lataa: function (osoite) {
      Soitin.tilaEl.textContent = _('Avataan…');
      while (video.firstChild) video.removeChild(video.firstChild);
      video.src = osoite;
      video.load();
      var p = video.play();
      if (p && p.catch) p.catch(function (e) { Diag.loki('play', { virhe: String(e && e.name) }); });
    },
    raportoi: function (tapahtuma, jatkuu) {
      var pb = Soitin.pb, it = Soitin.kohde;
      if (!pb || !it || Soitin.suoraTila) return;
      var s = video.currentTime || 0;
      if (tapahtuma !== 'start' && s < 1 && Soitin.odottavaKohta > 1) s = Soitin.odottavaKohta;
      var raportti = { event: tapahtuma, itemId: it.id, mediaSourceId: pb.mediaSourceId, playSessionId: pb.playSessionId, playMethod: pb.playMethod,
        positionTicks: Math.round(s * TICKS), isPaused: !!video.paused, jatkuu: !!jatkuu };
      if (tapahtuma === 'start' && Soitin.lisat && Soitin.lisat.laatuLaski) raportti.laatuLaski = Soitin.lisat.laatuLaski;
      kutsu('POST', '/api/playback/report', raportti).then(function () {}, function () {});
    },
    vapauta: function (pb) {
      if (pb && pb.mode === 'jellyfin' && (pb.liveStreamId || pb.playSessionId)) {
        kutsu('POST', '/api/livetv/stop', { liveStreamId: pb.liveStreamId || null, playSessionId: pb.playSessionId || null }).then(function () {}, function () {});
      }
    },
    pysayta: function (jatkuu, etaJatkuu) {
      if (!Soitin.auki) { if (!etaJatkuu) Soitin.eta = null; return; }
      Soitin.sukupolvi++;
      clearInterval(Soitin.raportti); clearTimeout(Soitin.osdAjastin); clearTimeout(Soitin.hakuAjastin); clearInterval(Soitin.seuraavaAjastin);
      Soitin.seuraava = null; Soitin.kohtaukset = null;
      Soitin.haku = null; Soitin.lista = null;
      Laatu.nollaa();
      if (Soitin.suoraTila) Soitin.vapauta(Soitin.pb); else Soitin.raportoi('stop', etaJatkuu);
      if (!etaJatkuu) Soitin.eta = null;
      try { video.pause(); } catch (e) { /* ei toistoa */ }
      video.removeAttribute('src');
      while (video.firstChild) video.removeChild(video.firstChild);
      video.load();
      Soitin.pb = null;
      Soitin.auki = false;
      if (!jatkuu) {
        document.body.classList.remove('toisto');
        soitinEl.className = 'piilo';
        var n = pino[pino.length - 1];
        if (n && n.palattu) n.palattu();
      }
    },
    vaihdaKanava: function (suunta) {
      var l = Soitin.kanavat || [];
      if (!l.length || !Soitin.kanava) return;
      var i = 0;
      for (var j = 0; j < l.length; j++) if (l[j].id === Soitin.kanava.id) i = j;
      Soitin.suora(l[(i + suunta + l.length) % l.length]);
    },
    siirry: function (s) {
      var pituus = Soitin.pituus();
      if (!pituus) return;
      var pohja = Soitin.haku !== null ? Soitin.haku : video.currentTime;
      Soitin.haku = Math.max(0, Math.min(pituus - 5, pohja + s));
      Soitin.paivita();
      Soitin.osd(true);
      clearTimeout(Soitin.hakuAjastin);
      Soitin.hakuAjastin = setTimeout(function () {
        try { video.currentTime = Soitin.haku; } catch (e) { Diag.loki('haku', { virhe: String(e) }); }
        Soitin.haku = null;
        Soitin.osd(false);
      }, 700);
    },
    pituus: function () {
      var d = video.duration;
      if (d && isFinite(d) && d > 0) return d;
      return Soitin.pb && Soitin.pb.durationTicks ? Soitin.pb.durationTicks / TICKS : 0;
    },
    paivita: function () {
      if (Soitin.suoraTila || !Soitin.auki) return;
      var p = Soitin.pituus(), s = Soitin.haku !== null ? Soitin.haku : video.currentTime || 0;
      Soitin.tay.style.width = (p ? Math.min(100, s / p * 100) : 0) + '%';
      Soitin.ajatV.textContent = kesto(s);
      Soitin.ajatO.textContent = p ? kesto(p) : '';
    },
    tekstilista: function () {
      var pb = Soitin.pb;
      if (!pb || Soitin.suoraTila) return;
      var subs = pb.subtitles || [], aanet = pb.audioTracks || [];
      var l = el('div', 'lista'), ikkuna = el('div', 'kikkuna'), v = el('div', 'vierij');
      lisaa(l, lisaa(ikkuna, v));
      v.appendChild(el('h2', null, _('Tekstitys')));
      function rivi(nimi, valittu, valitse, tunniste) {
        var r = valittava(el('div', 'jakso', (valittu ? '✓ ' : '') + nimi), valitse, tunniste + ' ' + nimi);
        v.appendChild(r);
        return r;
      }
      var eka = rivi(_('Ei tekstitystä'), Soitin.tekstiValinta === -1, function () { Soitin.valitseTeksti(-1); }, 'tekstitys');
      subs.slice().sort(function (a, b) { return kieliJarjestys(a.language) - kieliJarjestys(b.language) || a.index - b.index; }).forEach(function (t) {
        rivi(kieliNimi(t), Soitin.tekstiValinta === t.index, function () { Soitin.valitseTeksti(t.index); }, 'tekstitys');
      });
      // Ajoitus valitulle tekstimuotoiselle tekstitykselle (ydin siirtää ajat: siirto=<ms>).
      var raitaNyt = null;
      subs.forEach(function (t) { if (t.index === Soitin.tekstiValinta && t.kind === 'text' && t.url) raitaNyt = t; });
      if (raitaNyt) {
        var ajoitusOts = el('h2', null, pari(_('Tekstityksen ajoitus'), Soitin.siirtoTeksti()));
        ajoitusOts.setAttribute('data-ajoitus', '1');
        v.appendChild(ajoitusOts);
        var muuta = function (ms) {
          return function () {
            Soitin.siirraTekstia(raitaNyt, ms === null ? 0 : Soitin.tekstiSiirto + ms);
            ajoitusOts.textContent = pari(_('Tekstityksen ajoitus'), Soitin.siirtoTeksti());
          };
        };
        v.appendChild(valittava(el('div', 'jakso', _('Aiemmin (−0,25 s)')), muuta(-250), 'ajoitus aiemmin'));
        v.appendChild(valittava(el('div', 'jakso', _('Myöhemmin (+0,25 s)')), muuta(250), 'ajoitus myöhemmin'));
        v.appendChild(valittava(el('div', 'jakso', _('Nollaa')), muuta(null), 'ajoitus nollaa'));
      }
      if (aanet.length > 1) {
        v.appendChild(el('h2', null, _('Ääni')));
        aanet.forEach(function (t) {
          rivi(aaniNimi(t), Soitin.aaniValinta === t.index, function () { Soitin.valitseAani(t.index); }, 'ääni');
        });
      }
      v._vara = [56, 4]; // otsikko näkyy, kun palataan ylimmälle riville
      Soitin.avaaLista(l, ikkuna, v, 780);
      kohdista(eka);
      Soitin.osd(true);
    },
    /** Lista ruudulle: lyhyt ilman tyhjää tilaa, pitkä (kymmeniä raitoja tai kohtauksia) vierii ikkunassaan. */
    avaaLista: function (l, ikkuna, v, enintaan) {
      soitinEl.appendChild(l);
      Soitin.lista = l;
      ikkuna.style.height = Math.min(enintaan, v.offsetHeight) + 'px';
      v._ikkuna = ikkuna;
    },
    /** Kohtaukset toistettavalle versiolle (tiedoston luvut tai viiden minuutin välein). */
    haeKohtaukset: function (it, pb, g) {
      kutsu('GET', '/api/items/' + encodeURIComponent(it.id) + '/kohtaukset?lahde=' + encodeURIComponent(pb.mediaSourceId || it.id)).then(function (r) {
        if (g !== Soitin.sukupolvi || !r || !r.kohtaukset || !r.kohtaukset.length) return;
        Soitin.kohtaukset = r;
        if (!Soitin.seuraava) Soitin.vihje.textContent = _('OK: tauko · ◀ ▶: siirry · ▲: kohtaukset · ▼: tekstitys ja ääni · Takaisin: lopeta');
      }, function () { /* virhe: ei kohtauksia */ });
    },
    kohtauslista: function () {
      var kk = Soitin.kohtaukset;
      if (!kk) return;
      var ROOLIT = { alkutunnus: _('Alkutunnus'), lopputekstit: _('Lopputekstit'), kertaus: _('Kertaus') };
      var l = el('div', 'lista kohtauslista');
      l.appendChild(el('h2', null, _('Kohtaukset')));
      if (kk.laji === 'automaattinen') l.appendChild(el('div', 'himmea', _('Viiden minuutin välein')));
      var ikkuna = el('div', 'kikkuna'), v = el('div', 'vierij');
      lisaa(ikkuna, v); lisaa(l, ikkuna);
      var nyt = video.currentTime || 0, nykyinen = null;
      kk.kohtaukset.forEach(function (x, i) {
        var nimi = x.nimi || ROOLIT[x.rooli] || _('Kohtaus {n}', { n: i + 1 });
        var r = valittava(el('div', 'jakso'), function () { Soitin.valitseKohtaus(x.alku); }, 'kohtaus ' + nimi);
        lisaa(r, el('span', 'kaika', kesto(x.alku)), document.createTextNode(nimi));
        if (x.alku <= nyt + 0.5) nykyinen = r;
        v.appendChild(r);
      });
      if (nykyinen) nykyinen.classList.add('valittu');
      Soitin.avaaLista(l, ikkuna, v, 560);
      kohdista(nykyinen || v.firstChild);
      Soitin.osd(true);
    },
    valitseKohtaus: function (alku) {
      Soitin.suljeLista();
      try { video.currentTime = alku; } catch (e) { Diag.loki('haku', { virhe: String(e) }); }
      if (video.paused) video.play();
      Diag.loki('kohtaus', { alku: Math.round(alku) });
    },
    valitseAani: function (indeksi) {
      var it = Soitin.kohde, kohta = Math.round((video.currentTime || 0) * TICKS);
      Soitin.suljeLista();
      if (indeksi === Soitin.aaniValinta) return;
      Diag.loki('aani', { indeksi: indeksi });
      // Ääniraidan vaihto: toisto avataan uudelleen samasta kohdasta, oma tekstitysvalinta säilyy.
      Soitin.toista(it, kohta, Soitin.samaToisto({ audioIndex: indeksi }));
    },
    suljeLista: function () {
      if (Soitin.lista) { soitinEl.removeChild(Soitin.lista); Soitin.lista = null; kohd = null; Soitin.osd(false); }
    },
    valitseTeksti: function (indeksi) {
      var pb = Soitin.pb, it = Soitin.kohde, kohta = Math.round((video.currentTime || 0) * TICKS);
      Soitin.suljeLista();
      var raita = null;
      (pb.subtitles || []).forEach(function (s) { if (s.index === indeksi) raita = s; });
      var poltettuNyt = false;
      (pb.subtitles || []).forEach(function (s) { if (s.index === Soitin.tekstiValinta && s.kind === 'burn') poltettuNyt = true; });
      if ((raita && raita.kind === 'burn') || poltettuNyt || (raita && !raita.url)) {
        // Kuvaan piirrettävä tekstitys (tai sen poisto): toisto avataan uudelleen samasta kohdasta.
        Soitin.toista(it, kohta, Soitin.samaToisto({ subtitleIndex: indeksi }));
        return;
      }
      while (video.firstChild) video.removeChild(video.firstChild);
      Soitin.tekstiValinta = Soitin.tekstiOma = indeksi;
      if (raita && raita.url) Soitin.liitaTeksti(raita);
      Diag.loki('tekstitys', { indeksi: indeksi, kieli: raita ? raita.language : null, laji: raita ? raita.kind : null });
    },
    /** "+0,50 s", "−1,25 s" tai "0,00 s"; englanniksi ja kiinaksi desimaalipiste. */
    siirtoTeksti: function () {
      var ms = Soitin.tekstiSiirto || 0, a = Math.abs(ms);
      return (ms > 0 ? '+' : ms < 0 ? '−' : '') + Math.floor(a / 1000) + (KIELI === 'en' || KIELI === 'zh' ? '.' : ',') + kaksi(Math.floor(a % 1000 / 10)) + (KIELI === 'zh' ? ' 秒' : ' s');
    },
    /** Ajoituksen muutos: tallennus tälle laitteelle ja raidan lataus uudelleen siirrettynä (lista jää auki). */
    siirraTekstia: function (raita, ms) {
      Soitin.tekstiSiirto = Math.max(-60000, Math.min(60000, Math.round(ms)));
      if (Soitin.kohde) muisti('tekstisiirto.' + Soitin.kohde.id, Soitin.tekstiSiirto === 0 ? null : Soitin.tekstiSiirto);
      Soitin.liitaTeksti(raita);
      Diag.loki('tekstitys', { ajoitus: Soitin.tekstiSiirto, indeksi: raita.index });
    },
    liitaTeksti: function (raita) {
      while (video.firstChild) video.removeChild(video.firstChild);
      Soitin.tekstiValinta = raita.index;
      var t = document.createElement('track');
      t.kind = 'subtitles'; t.srclang = raita.language || 'fi'; t.label = raita.title || '';
      t.src = BASE + raita.url + (Soitin.tekstiSiirto ? (raita.url.indexOf('?') >= 0 ? '&' : '?') + 'siirto=' + Soitin.tekstiSiirto : '');
      t.default = true;
      t.addEventListener('error', function () { Diag.loki('tekstitys', { virhe: 'raita ei latautunut', indeksi: raita.index }); });
      t.addEventListener('load', function () { Diag.loki('tekstitys', { ladattu: raita.index, riveja: t.track && t.track.cues ? t.track.cues.length : null }); });
      video.appendChild(t);
      setTimeout(function () { if (video.textTracks && video.textTracks[0]) video.textTracks[0].mode = 'showing'; }, 300);
    },

    /** Jakson lopussa: seuraava jakso alkaa itsestään 10 sekunnin kuluttua (OK = heti, Takaisin = lopeta). */
    odotaSeuraavaa: function (jakso) {
      Soitin.seuraava = jakso;
      Soitin.jatko = Soitin.jatkoKielet();
      var jaljella = 10;
      Soitin.pb = null; // ei raportoida enää päättynyttä jaksoa
      function nayta() {
        Soitin.tilaEl.textContent = pari(_('Seuraava jakso alkaa {n} sekunnin kuluttua', { n: jaljella }), (jakso.indexNumber ? jakso.indexNumber + '. ' : '') + jakso.name);
        Soitin.vihje.textContent = _('OK: aloita heti · Takaisin: lopeta');
        Soitin.osd(true);
      }
      nayta();
      clearInterval(Soitin.seuraavaAjastin);
      Soitin.seuraavaAjastin = setInterval(function () {
        if (!Soitin.auki || Soitin.seuraava !== jakso) return clearInterval(Soitin.seuraavaAjastin);
        if (--jaljella <= 0) { clearInterval(Soitin.seuraavaAjastin); Soitin.toista(jakso, 0, Soitin.jatko); } else nayta();
      }, 1000);
    },

    /** Valittu ääni ja tekstitys seuraavaan jaksoon kielenä (vain jos niitä valittiin). */
    jatkoKielet: function () {
      var l = Soitin.lisat || {}, pb = Soitin.pb;
      if (l.audioIndex === undefined && Soitin.tekstiOma === undefined && !l.aaniKieli && !l.tekstiKieli) return undefined;
      var out = {};
      ((pb && pb.audioTracks) || []).forEach(function (a) { if (a.index === Soitin.aaniValinta && aaniAvain(a)) out.aaniKieli = aaniAvain(a); });
      if (Soitin.tekstiOma === -1) out.tekstiKieli = 'ei';
      else if (Soitin.tekstiOma !== undefined) ((pb && pb.subtitles) || []).forEach(function (x) { if (x.index === Soitin.tekstiValinta && kieliKoodi(x.language)) out.tekstiKieli = kieliKoodi(x.language); });
      if (!out.aaniKieli && l.aaniKieli) out.aaniKieli = l.aaniKieli;
      if (!out.tekstiKieli && l.tekstiKieli) out.tekstiKieli = l.tekstiKieli;
      return out;
    },

    nappain: function (k) {
      if (Soitin.seuraava && !Soitin.lista) {
        var j = Soitin.seuraava;
        if (k === 'ok' || k === 'toista' || k === 'toistatauko') { clearInterval(Soitin.seuraavaAjastin); Soitin.toista(j, 0, Soitin.jatko); }
        else if (k === 'takaisin' || k === 'seis') { clearInterval(Soitin.seuraavaAjastin); Soitin.seuraava = null; Soitin.pysayta(false); }
        return;
      }
      if (Soitin.lista) {
        if (k === 'takaisin') Soitin.suljeLista();
        else if (k === 'ylos' || k === 'alas') liiku(k, Soitin.lista);
        else if (k === 'ok' && kohd && kohd._valitse) kohd._valitse();
        return;
      }
      if (k === 'takaisin' || k === 'seis') { Soitin.pysayta(false); return; }
      if (Soitin.suoraTila) {
        if (k === 'ylos' || k === 'kanava+') Soitin.vaihdaKanava(1);
        else if (k === 'alas' || k === 'kanava-') Soitin.vaihdaKanava(-1);
        else if (k === 'ok') {
          var pb = Soitin.pb;
          if (pb && pb.subtitles && pb.subtitles.available && soitinEl.className.indexOf('osdpois') < 0) {
            muisti('tvteksti', pb.subtitles.on ? '0' : '1');
            Soitin.suora(Soitin.kanava);
          } else Soitin.osd(false);
        } else Soitin.osd(false);
        return;
      }
      if (k === 'ok' || k === 'toistatauko') { if (video.paused) video.play(); else video.pause(); Soitin.osd(false); }
      else if (k === 'toista') { video.play(); Soitin.osd(false); }
      else if (k === 'tauko') { video.pause(); Soitin.osd(true); }
      else if (k === 'vasen' || k === 'kelaa-') Soitin.siirry(k === 'vasen' ? -10 : -60);
      else if (k === 'oikea' || k === 'kelaa+') Soitin.siirry(k === 'oikea' ? 10 : 60);
      else if (k === 'ylos' && Soitin.kohtaukset) Soitin.kohtauslista();
      else if (k === 'ylos' || k === 'alas') Soitin.tekstilista();
      else Soitin.osd(false);
    }
  };

  video.addEventListener('loadedmetadata', function () {
    Diag.loki('video', { tapahtuma: 'metatiedot', kesto: video.duration, koko: [video.videoWidth, video.videoHeight] });
    if (Soitin.odottavaKohta > 1 && video.currentTime < 1) { try { video.currentTime = Soitin.odottavaKohta; } catch (e) { Diag.loki('haku', { virhe: String(e) }); } }
  });
  video.addEventListener('playing', function () { if (Soitin.auki) { Laatu.jatkuu(); Soitin.toistui = true; Soitin.tilaEl.textContent = ''; Soitin.osd(false); Diag.loki('video', { tapahtuma: 'toistuu', kohta: Math.round(video.currentTime) }); } });
  video.addEventListener('waiting', function () { if (Soitin.auki) { Soitin.tilaEl.textContent = _('Ladataan…'); Laatu.odottaa(); } });
  video.addEventListener('seeking', function () { Laatu.kelattu = Date.now(); });
  video.addEventListener('pause', function () { if (Soitin.auki && !Soitin.suoraTila) { Soitin.tilaEl.textContent = _('Tauko'); Soitin.osd(true); } });
  video.addEventListener('timeupdate', function () { Soitin.paivita(); });
  video.addEventListener('ended', function () {
    if (!Soitin.auki || Soitin.suoraTila) return;
    var it = Soitin.kohde;
    if (!it || it.type !== 'episode' || Soitin.eta) return Soitin.pysayta(false);
    Soitin.raportoi('stop');
    var g = Soitin.sukupolvi;
    kutsu('GET', '/api/items/' + encodeURIComponent(it.id) + '/next').then(function (r) {
      if (g !== Soitin.sukupolvi || !Soitin.auki) return;
      if (!r || !r.next) return Soitin.pysayta(false);
      Soitin.odotaSeuraavaa(r.next);
    }, function () { if (g === Soitin.sukupolvi) Soitin.pysayta(false); });
  });
  video.addEventListener('error', function () {
    if (!Soitin.auki || !video.getAttribute('src')) return;
    var koodi = video.error ? video.error.code : 0;
    Diag.loki('video', { tapahtuma: 'virhe', koodi: koodi });
    var pb = Soitin.pb;
    if (Soitin.suoraTila && pb && pb.subtitles && pb.subtitles.on && Soitin.kanava) {
      // Tekstitetty lähetys ei toistu: kanava avataan kerran ilman tekstitystä.
      ilmoita(_('Tekstitys ei ole juuri nyt saatavilla tällä kanavalla.'));
      Soitin.suora(Soitin.kanava, true);
      return;
    }
    if (!Soitin.suoraTila && Soitin.kokeilu && Soitin.kohde) {
      // Kokeiluasetus (alkuperäinen ääni tai kuva) ei toistunut tällä televisiolla: sama kohta yhteensopivana.
      Diag.loki('kokeilu', { toistui: false, koodi: koodi, aani: muisti('alkupaani'), kuva: muisti('alkupkuva') });
      ilmoita(_('Tämä ei toistunut alkuperäisenä. Vaihdoin yhteensopivaan muotoon.'), 6000);
      Soitin.toista(Soitin.kohde, Math.round((video.currentTime || Soitin.odottavaKohta || 0) * TICKS), Soitin.samaToisto({ varma: true }));
      return;
    }
    Soitin.virhe(_('Toisto keskeytyi (virhe {koodi}).', { koodi: koodi }));
  });

  // ------------------------------------------------------------ etätoisto puhelimesta tai selaimesta

  /* "Toista telkkarissa": sama komentokanava kuin Android TV -sovelluksella: GET /api/laite/komennot?odota=25 (pitkä
     kysely), komennot toista, lupa, lupa_peru, lopeta, ohjaus ja paivitys. Televisio näkyy puhelimen listalla vain, kun
     kanava on auki (Deplex ruudulla). */
  var Kanava = {
    sukupolvi: 0,
    kaynnista: function () {
      if (!token || document.hidden) return;
      var g = ++Kanava.sukupolvi;
      function kierros() {
        if (g !== Kanava.sukupolvi || !token || document.hidden) return;
        kutsu('GET', '/api/laite/komennot?odota=25&ohjaus=1').then(function (r) {
          if (g !== Kanava.sukupolvi) return;
          if (r && r.komento) {
            try { Kanava.kasittele(r.komento); } catch (e) { Diag.loki('kanava', { virhe: String(e && e.message || e) }); }
          }
          kierros();
        }, function (v) {
          if (g !== Kanava.sukupolvi) return;
          if (v.status === 401 || v.status === 403) return; // ei laitteen istuntoa: kanava kiinni
          setTimeout(kierros, v.status === 0 ? 5000 : 15000);
        });
      }
      kierros();
    },
    seis: function (poistui) {
      Kanava.sukupolvi++;
      if (poistui && token) kutsu('DELETE', '/api/laite/komennot').then(function () {}, function () {});
    },
    kasittele: function (c) {
      Diag.loki('etatoisto', { tyyppi: c.tyyppi, toiminto: c.toiminto || null });
      if (c.tyyppi === 'toista') {
        Lupa.sulje();
        var it = { id: c.itemId, name: c.nimi || 'Deplex', year: c.tarkenne || '' };
        var lisat = { eta: { id: c.id, tunniste: c.tunniste, itemId: c.itemId, pyytaja: c.pyytaja || _('Puhelin') } };
        if (typeof c.audioIndex === 'number') lisat.audioIndex = c.audioIndex;
        if (typeof c.subtitleIndex === 'number') lisat.subtitleIndex = c.subtitleIndex;
        Soitin.toista(it, c.startTicks || 0, lisat);
      } else if (c.tyyppi === 'lupa') {
        Lupa.avaa(c);
      } else if (c.tyyppi === 'lupa_peru') {
        if (Lupa.auki && Lupa.id === c.id) Lupa.sulje();
      } else if (c.tyyppi === 'lopeta') {
        if (Soitin.eta && Soitin.eta.id === c.id) { Soitin.pysayta(false); ilmoita(_('Puhelin lopetti toiston.')); }
      } else if (c.tyyppi === 'ohjaus') {
        if (!Soitin.eta || Soitin.eta.id !== c.id || !Soitin.auki) return;
        if (c.toiminto === 'tauko') { video.pause(); Soitin.osd(true); }
        else if (c.toiminto === 'jatka') { video.play(); Soitin.osd(false); }
        else if (c.toiminto === 'siirry' && typeof c.kohta === 'number') {
          try { video.currentTime = Math.max(0, c.kohta); } catch (e) { Diag.loki('haku', { virhe: String(e) }); }
          Soitin.osd(false);
        } else if (c.toiminto === 'tekstitys' && typeof c.indeksi === 'number') { Soitin.valitseTeksti(c.indeksi); return; }
        else if (c.toiminto === 'aani' && typeof c.indeksi === 'number') { Soitin.valitseAani(c.indeksi); return; }
        setTimeout(function () { Soitin.raportoi('progress'); }, 800);
      } else if (c.tyyppi === 'paivitys') {
        // Kerran kymmenessä minuutissa: kevyt päivittyy latautumalla uudelleen (ei silmukkaa, jos tarjous toistuu).
        if (!Soitin.auki && !Lupa.auki && Date.now() - KAYNNISTETTY > 600000) location.reload();
      }
    }
  };

  /** Lupakysely: toinen tili haluaa toistaa tässä televisiossa (Salli kerran / Salli aina / Hylkää, 30 s). */
  var Lupa = {
    auki: false, id: null, el: null, napit: [], valittu: 0, ajastin: null,
    avaa: function (c) {
      Lupa.sulje();
      Lupa.auki = true; Lupa.id = c.id;
      var e = el('div', 'lupa'), kehys = el('div', 'lupakehys');
      var aikaa = Math.max(5, c.aikaa || 30);
      var laskuri = el('div', 'himmea', '');
      lisaa(kehys, el('h2', null, _('{kuka} haluaa katsoa televisiosta', { kuka: c.pyytaja || _('Joku') })),
        el('div', 'lupanimi', (c.nimi || '') + (c.tarkenne ? ' · ' + c.tarkenne : '')));
      var rivi = el('div', 'lupanapit');
      var vaihtoehdot = [['kerran', _('Salli kerran')]];
      if (c.aina) vaihtoehdot.push(['aina', _('Salli aina')]);
      vaihtoehdot.push(['hylkaa', _('Hylkää')]);
      Lupa.napit = vaihtoehdot.map(function (v) {
        var b = el('div', 'nappi', v[1]);
        b._vastaus = v[0];
        b.setAttribute('data-nimi', 'lupa ' + v[1]);
        rivi.appendChild(b);
        return b;
      });
      lisaa(kehys, rivi, laskuri);
      e.appendChild(kehys);
      document.body.appendChild(e);
      Lupa.el = e;
      Lupa.kohdista(0);
      function nayta() { laskuri.textContent = _('Vastaa {n} s kuluessa. Takaisin hylkää.', { n: aikaa }); }
      nayta();
      Lupa.ajastin = setInterval(function () { if (--aikaa <= 0) Lupa.sulje(); else nayta(); }, 1000);
      if (Soitin.auki) Soitin.osd(true);
    },
    kohdista: function (i) {
      Lupa.valittu = Math.max(0, Math.min(Lupa.napit.length - 1, i));
      Lupa.napit.forEach(function (b, j) { if (j === Lupa.valittu) b.classList.add('kohd'); else b.classList.remove('kohd'); });
      if (KOE) Diag.loki('kohdistus', { nakyma: 'lupa', teksti: Lupa.napit[Lupa.valittu].textContent });
    },
    vastaa: function (vastaus) {
      var id = Lupa.id;
      Lupa.sulje();
      kutsu('POST', '/api/laite/lupa', { id: id, vastaus: vastaus }).then(function () {
        if (vastaus === 'hylkaa') ilmoita(_('Toisto hylättiin.'));
      }, function (v) { if (v.status === 404) ilmoita(_('Pyyntö ehti vanhentua.')); });
    },
    nappain: function (k) {
      if (k === 'vasen') Lupa.kohdista(Lupa.valittu - 1);
      else if (k === 'oikea') Lupa.kohdista(Lupa.valittu + 1);
      else if (k === 'ok') Lupa.vastaa(Lupa.napit[Lupa.valittu]._vastaus);
      else if (k === 'takaisin') Lupa.vastaa('hylkaa');
    },
    sulje: function () {
      clearInterval(Lupa.ajastin);
      if (Lupa.el && Lupa.el.parentNode) Lupa.el.parentNode.removeChild(Lupa.el);
      Lupa.el = null; Lupa.auki = false; Lupa.id = null; Lupa.napit = [];
    }
  };

  /** Kielen vaihdon vahvistus molemmilla kielillä (vanha ja uusi). */
  var Kielivahvistus = {
    auki: false, el: null, napit: [], valittu: 0, jatko: null,
    avaa: function (vanha, uusi, jatko) {
      Kielivahvistus.sulje();
      Kielivahvistus.auki = true; Kielivahvistus.jatko = jatko;
      var e = el('div', 'lupa kielivahvistus'), kehys = el('div', 'lupakehys');
      var lv = el('div', 'liputrivi');
      lv.innerHTML = LIPUT[vanha] + '<span class="nuoli">→</span>' + LIPUT[uusi];
      lisaa(kehys, lv);
      var l1 = el('h2', null, kieliLause(vanha, vanha, uusi)); l1.setAttribute('lang', vanha);
      kehys.appendChild(l1);
      if (uusi !== vanha) { var l2 = el('h2', 'toinen', kieliLause(uusi, vanha, uusi)); l2.setAttribute('lang', uusi); kehys.appendChild(l2); }
      var rivi = el('div', 'lupanapit');
      var ok = el('div', 'nappi', KIELI_LAUSE[uusi].ok === KIELI_LAUSE[vanha].ok ? KIELI_LAUSE[uusi].ok : KIELI_LAUSE[vanha].ok + ' · ' + KIELI_LAUSE[uusi].ok);
      var peru = el('div', 'nappi', KIELI_LAUSE[vanha].peru + ' · ' + KIELI_LAUSE[uusi].peru);
      ok._vastaus = true; peru._vastaus = false;
      ok.setAttribute('data-nimi', 'kieli OK'); peru.setAttribute('data-nimi', 'kieli peruuta');
      Kielivahvistus.napit = [ok, peru];
      lisaa(rivi, ok, peru);
      kehys.appendChild(rivi);
      e.appendChild(kehys);
      document.body.appendChild(e);
      Kielivahvistus.el = e;
      Kielivahvistus.kohdista(0);
    },
    kohdista: function (i) {
      Kielivahvistus.valittu = Math.max(0, Math.min(Kielivahvistus.napit.length - 1, i));
      Kielivahvistus.napit.forEach(function (b, j) { if (j === Kielivahvistus.valittu) b.classList.add('kohd'); else b.classList.remove('kohd'); });
      if (KOE) Diag.loki('kohdistus', { nakyma: 'kielivahvistus', teksti: Kielivahvistus.napit[Kielivahvistus.valittu].textContent });
    },
    nappain: function (k) {
      if (k === 'vasen') Kielivahvistus.kohdista(Kielivahvistus.valittu - 1);
      else if (k === 'oikea') Kielivahvistus.kohdista(Kielivahvistus.valittu + 1);
      else if (k === 'ok') {
        var jatko = Kielivahvistus.napit[Kielivahvistus.valittu]._vastaus ? Kielivahvistus.jatko : null;
        Kielivahvistus.sulje();
        if (jatko) jatko();
      } else if (k === 'takaisin') Kielivahvistus.sulje();
    },
    sulje: function () {
      if (Kielivahvistus.el && Kielivahvistus.el.parentNode) Kielivahvistus.el.parentNode.removeChild(Kielivahvistus.el);
      Kielivahvistus.el = null; Kielivahvistus.auki = false; Kielivahvistus.napit = []; Kielivahvistus.jatko = null;
    }
  };

  // ------------------------------------------------------------ näppäimet

  var NAPIT = { 37: 'vasen', 38: 'ylos', 39: 'oikea', 40: 'alas', 13: 'ok', 10009: 'takaisin', 8: 'takaisin', 27: 'takaisin', 461: 'takaisin',
    10252: 'toistatauko', 415: 'toista', 19: 'tauko', 413: 'seis', 417: 'kelaa+', 412: 'kelaa-', 427: 'kanava+', 428: 'kanava-', 10182: 'poistu' };
  function rekisteroi() {
    try {
      if (window.tizen && window.tizen.tvinputdevice) {
        window.tizen.tvinputdevice.registerKeyBatch(['MediaPlayPause', 'MediaPlay', 'MediaPause', 'MediaStop', 'MediaFastForward', 'MediaRewind', 'ChannelUp', 'ChannelDown',
          '0', '1', '2', '3', '4', '5', '6', '7', '8', '9']);
      }
    } catch (e) { Diag.loki('napit', { virhe: String(e && e.message || e) }); }
  }
  function poistu() {
    if (Soitin.auki) Soitin.pysayta(true);
    Kanava.seis(true);
    try { if (window.tizen) window.tizen.application.getCurrentApplication().exit(); } catch (e) { Diag.loki('poistu', { virhe: String(e) }); }
  }
  document.addEventListener('keydown', function (ev) {
    var koodi = ev.keyCode;
    var k = NAPIT[koodi];
    if (!k && koodi >= 48 && koodi <= 57) k = String(koodi - 48);
    if (!k && koodi >= 96 && koodi <= 105) k = String(koodi - 96);
    if (KOE) Diag.loki('nappain', { koodi: koodi, nimi: k || null });
    var ak = document.activeElement;
    if (ak && ak.tagName === 'INPUT') {
      // Tekstikenttä (haku): kirjoitus kuuluu kentälle. Valmis (OK tai television näppäimistön Valmis 65376),
      // Takaisin tai näppäimistön Peruuta (65385) sulkee kentän; alas siirtää tuloksiin.
      if (koodi === 13 || koodi === 65376 || koodi === 65385 || koodi === 10009 || koodi === 27 || koodi === 40) {
        ev.preventDefault();
        ak.blur();
        if (koodi === 40 || koodi === 13 || koodi === 65376) setTimeout(function () { var n0 = pino[pino.length - 1]; if (n0) liiku('alas', n0.el); }, 700);
      }
      return;
    }
    if (!k) return;
    ev.preventDefault();
    if (k === 'poistu') return poistu();
    if (Lupa.auki) return Lupa.nappain(k);
    if (Kielivahvistus.auki) return Kielivahvistus.nappain(k);
    if (Soitin.auki) return Soitin.nappain(k);
    var n = pino[pino.length - 1];
    if (!n) return;
    if (n.nappain && n.nappain(k)) return;
    if (k === 'ok') { if (kohd && kohd._valitse) kohd._valitse(); }
    else if (k === 'takaisin') { if (!takaisin()) poistu(); }
    else if (k === 'vasen' || k === 'oikea' || k === 'ylos' || k === 'alas') liiku(k, n.el);
  });
  document.addEventListener('visibilitychange', function () {
    if (document.hidden) { if (Soitin.auki) Soitin.pysayta(false); Lupa.sulje(); Kanava.seis(true); return; }
    Kanava.kaynnista();
    // Televisio pitää sovelluksen joskus muistissa päiväkausia: palatessa ladataan uudelleen, jotta päivitys tulee käyttöön.
    if (Date.now() - KAYNNISTETTY > 3600000 && !Soitin.auki) location.reload();
  });

  // ------------------------------------------------------------ käynnistys

  function aloita() {
    if (Soitin.auki) Soitin.pysayta(false);
    token = muisti('token');
    if (!token) return nayta(Liitos(), true);
    kutsu('GET', '/api/me').then(function (m) {
      me = m;
      Kanava.kaynnista();
      if (m.profile) nayta(Paa(), true); else nayta(Profiilit(), true);
    }, function (v) {
      if (v.status === 401) return; // kutsu() ohjasi jo liittämiseen
      var n = { nimi: 'virhe', el: el('div', 'keski') };
      var uudelleen = valittava(el('div', 'nappi', _('Yritä uudelleen')), aloita, _('Yritä uudelleen'));
      lisaa(n.el, el('h1', null, _('Deplex ei vastaa')), el('div', 'himmea', virheteksti(v)), uudelleen);
      n.avattu = function () { kohdista(uudelleen); };
      nayta(n, true);
    });
  }

  rekisteroi();
  Diag.loki('kaynnistys', Diag.kyvyt());
  aloita();
  window.MediaKevyt = { Diag: Diag, versio: VERSIO, lahde: LAHDE, kieli: KIELI };
  window.MEDIA_KEVYT_KAYNNISSA = true;
})();
/* MEDIA-KEVYT-LOPPU */
