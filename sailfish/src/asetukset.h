#pragma once

#include <QFile>
#include <QObject>
#include <QDir>
#include <QSettings>
#include <QStandardPaths>
#include <QUrl>

// Sovelluksen pysyvät asetukset. Laitetunniste ei näy QML:lle (vain `pariliitetty`); se lisätään pyyntöihin C++:ssa.
class Asetukset : public QObject {
    Q_OBJECT
    Q_PROPERTY(QString palvelin READ palvelin NOTIFY palvelinMuuttui)
    Q_PROPERTY(bool pariliitetty READ pariliitetty NOTIFY tunnisteMuuttui)
    Q_PROPERTY(QString laiteId READ laiteId NOTIFY tunnisteMuuttui)
    Q_PROPERTY(QString laitenimi READ laitenimi NOTIFY tunnisteMuuttui)
    Q_PROPERTY(bool hevc READ hevc WRITE asetaHevc NOTIFY muutMuuttui)
    Q_PROPERTY(QString laatu READ laatu WRITE asetaLaatu NOTIFY muutMuuttui)
    Q_PROPERTY(QString kieli READ kieli WRITE asetaKieli NOTIFY muutMuuttui)
    // 0.30.0: päivitysilmoitus, jonka käyttäjä siirsi myöhemmäksi (versio). Uudempi versio ilmoitetaan taas.
    Q_PROPERTY(QString ohitettuVersio READ ohitettuVersio WRITE asetaOhitettuVersio NOTIFY muutMuuttui)

public:
    // Sailjail sallii kirjoittamisen vain sovelluksen omaan hakemistoon (~/.config/<organisaatio>/<sovellus>/).
    explicit Asetukset(QObject *parent = nullptr) : QObject(parent), m_s(tiedosto(), QSettings::IniFormat) {
        // Tiedostossa on laitetunniste: vain käyttäjä saa lukea sitä.
        QFile::setPermissions(m_s.fileName(), QFile::ReadOwner | QFile::WriteOwner);
    }

    QString palvelin() const { return m_s.value("palvelin").toString(); }
    QString tunniste() const { return m_s.value("tunniste").toString(); }
    bool pariliitetty() const { return !tunniste().isEmpty(); }
    QString laiteId() const { return m_s.value("laiteId").toString(); }
    QString laitenimi() const { return m_s.value("laitenimi").toString(); }
    bool hevc() const { return m_s.value("hevc", false).toBool(); }
    QString laatu() const { return m_s.value("laatu", "auto").toString(); }
    QString kieli() const { return m_s.value("kieli").toString(); }
    QString ohitettuVersio() const { return m_s.value("ohitettuVersio").toString(); }
    void asetaOhitettuVersio(const QString &v) {
        m_s.setValue("ohitettuVersio", v.left(32));
        emit muutMuuttui();
    }

    // Pyyntö omalle palvelimelle: sama skeema, isäntä ja portti (ei merkkijonon alku).
    bool omaPalvelin(const QUrl &u) const {
        const QUrl p(palvelin());
        if (!p.isValid() || p.host().isEmpty()) return false;
        return u.scheme() == p.scheme() && u.host().compare(p.host(), Qt::CaseInsensitive) == 0
               && u.port(oletusportti(u)) == p.port(oletusportti(p));
    }

    // Uusi palvelin: edellisen palvelimen tunniste pois.
    Q_INVOKABLE void asetaPalvelin(const QString &osoite) {
        QString o = osoite.trimmed();
        while (o.endsWith('/')) o.chop(1);
        if (o == palvelin()) return;
        m_s.setValue("palvelin", o);
        unohdaTunniste();
        emit palvelinMuuttui();
    }

    Q_INVOKABLE void tallennaTunniste(const QString &tunniste, const QString &laiteId, const QString &nimi) {
        m_s.setValue("tunniste", tunniste);
        m_s.setValue("laiteId", laiteId);
        m_s.setValue("laitenimi", nimi);
        m_s.sync();
        QFile::setPermissions(m_s.fileName(), QFile::ReadOwner | QFile::WriteOwner);
        emit tunnisteMuuttui();
    }

    Q_INVOKABLE void unohdaTunniste() {
        m_s.remove("tunniste");
        m_s.remove("laiteId");
        m_s.sync();
        emit tunnisteMuuttui();
    }

    void asetaHevc(bool v) { m_s.setValue("hevc", v); emit muutMuuttui(); }
    void asetaLaatu(const QString &v) { m_s.setValue("laatu", v); emit muutMuuttui(); }
    void asetaKieli(const QString &v) { m_s.setValue("kieli", v); emit muutMuuttui(); }

signals:
    void palvelinMuuttui();
    void tunnisteMuuttui();
    void muutMuuttui();

private:
    static QString tiedosto() {
        const QString hakemisto = QStandardPaths::writableLocation(QStandardPaths::AppConfigLocation);
        QDir().mkpath(hakemisto);
        return hakemisto + QStringLiteral("/asetukset.ini");
    }
    static int oletusportti(const QUrl &u) { return u.scheme() == QLatin1String("https") ? 443 : 80; }
    QSettings m_s;
};
