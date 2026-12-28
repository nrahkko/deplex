package io.github.nrahkko.deplex.tv.ui

import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.nrahkko.deplex.tv.data.Api
import io.github.nrahkko.deplex.tv.data.ApiException
import kotlinx.coroutines.CancellationException
import org.json.JSONObject

private const val SIVU = 60

/**
 * 0.44.0: kirjaston valinnat, ladatut kohteet ja paikka ruudukossa. Säilyvät elokuvan sivulla käydessä ja kirjastosta
 * toiseen siirtyessä (`Navigaattori.kirjastot`), kunnes profiili vaihtuu tai sovellus käynnistyy uudelleen.
 */
class KirjastoTila {
    var sort by mutableStateOf("name")
    var nouseva by mutableStateOf(true)
    var kategoria by mutableStateOf("")
    var ika by mutableStateOf("")
    val kohteet = mutableStateListOf<JSONObject>()
    var yhteensa by mutableStateOf(-1)
    var virhe by mutableStateOf<String?>(null)
    /** false = palvelin on vanhempi kuin 0.43.0: pelkkä nimijärjestys ilman valintoja. */
    var tuettu by mutableStateOf(true)
    /** Ytimen `valinnat` (kategoriat ja ikäryhmät määrineen), haettu kun lista avataan ensimmäisen kerran. */
    var valinnat: JSONObject? = null
    var ruudukko by mutableStateOf(LazyGridState())
    /** Viimeksi kohdistettu kortti. */
    var kohdalla = 0
    /** Seuraavan sivun alku, null = kaikki haettu. */
    private var seuraava: Int? = 0
    private var kierros = 0
    private var haetaan = false

    val oletus: Boolean get() = sort == "name" && nouseva && kategoria.isEmpty() && ika.isEmpty()

    fun alusta() {
        kierros++
        haetaan = false
        kohteet.clear()
        yhteensa = -1
        virhe = null
        seuraava = 0
        kohdalla = 0
        ruudukko = LazyGridState()
    }

    fun oletukset() {
        sort = "name"
        nouseva = true
        kategoria = ""
        ika = ""
    }

    /** Seuraava sivu listan perään. Valinnan vaihtuessa kesken jäänyt vastaus hylätään (`kierros`). */
    suspend fun lisaa(api: Api, r: Ruutu.Kirjasto) {
        val oma = kierros
        while (!haetaan) {
            val alku = seuraava ?: return
            haetaan = true
            try {
                val js = hae(api, r, alku)
                if (oma != kierros) return
                virhe = null
                yhteensa = js.optInt("total", 0)
                seuraava = if (js.isNull("next")) null else js.optInt("next")
                // Sama kohde kahdesti (kirjasto muuttui sivujen välissä) kaataisi ruudukon avaimet.
                val ennen = kohteet.mapTo(HashSet()) { it.optString("id") }
                val uudet = js.optJSONArray("items")?.objects().orEmpty().filter { ennen.add(it.optString("id")) }
                kohteet.addAll(uudet)
                // Koko sivu voi puuttua (rajattu luettelon jälkeen): jatketaan seuraavaan.
                if (uudet.isNotEmpty()) return
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                if (oma == kierros) virhe = if (e is ApiException) Teksti.virhe else Teksti.pariVirhe
                return
            } finally {
                if (oma == kierros) haetaan = false
            }
        }
    }

    private suspend fun hae(api: Api, r: Ruutu.Kirjasto, alku: Int): JSONObject {
        if (tuettu) {
            try {
                return api.nakyma(r.id, sort, nouseva, kategoria, ika, alku, SIVU)
            } catch (e: ApiException) {
                if (e.status != 404) throw e
                tuettu = false
            }
        }
        val tyyppi = when (r.tyyppi) {
            "movies" -> "movie"
            "tvshows" -> "series"
            else -> null
        }
        val js = api.items(r.id, tyyppi, alku, SIVU)
        val saatu = alku + (js.optJSONArray("items")?.length() ?: 0)
        if (saatu > alku && saatu < js.optInt("total", 0)) js.put("next", saatu)
        return js
    }
}
