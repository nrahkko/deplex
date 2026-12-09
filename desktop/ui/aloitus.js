// Aloitussivu: kysyy Deplex-palvelimen osoitteen. Sovellus tarkistaa osoitteen ja avaa palvelimen käyttöliittymän.
(function () {
  const fi = (navigator.language || '').toLowerCase().startsWith('fi');
  const t = fi
    ? {
        johdanto: 'Anna Deplex-palvelimesi osoite. Sama osoite, jolla avaat Deplexin selaimessa.',
        osoite: 'Palvelimen osoite',
        jatka: 'Yhdistä',
        vihje: 'Osoitteen voi vaihtaa myöhemmin valikosta Deplex → Vaihda palvelin. Videot toistetaan mpv:llä, jos se on asennettu.',
        virhe: 'Osoitteeseen ei saatu yhteyttä, tai se ei ole Deplex-palvelin: '
      }
    : {
        johdanto: 'Enter the address of your Deplex server, the same one you open Deplex with in a browser.',
        osoite: 'Server address',
        jatka: 'Connect',
        vihje: 'You can change the address later from Deplex → Change server. Videos play with mpv if it is installed.',
        virhe: 'Could not reach the address, or it is not a Deplex server: '
      };
  document.documentElement.lang = fi ? 'fi' : 'en';
  document.getElementById('johdanto').textContent = t.johdanto;
  document.getElementById('osoite-nimi').textContent = t.osoite;
  document.getElementById('jatka').textContent = t.jatka;
  document.getElementById('vihje').textContent = t.vihje;
  const invoke = window.__TAURI_INTERNALS__.invoke;
  const kentta = document.getElementById('osoite');
  const virhe = document.getElementById('virhe');
  const nappi = document.getElementById('jatka');
  invoke('palvelin_hae').then((o) => { if (o) kentta.value = o; }).catch(() => {});
  document.getElementById('lomake').addEventListener('submit', async (e) => {
    e.preventDefault();
    virhe.hidden = true;
    nappi.disabled = true;
    try {
      await invoke('palvelin_aseta', { osoite: kentta.value.trim() });
    } catch (err) {
      virhe.textContent = t.virhe + String(err);
      virhe.hidden = false;
    } finally {
      nappi.disabled = false;
    }
  });
})();
