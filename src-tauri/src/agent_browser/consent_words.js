// The words and identifiers the consent script (consent.js) goes by: the reject buttons of the
// known consent platforms, and what a button says that rejects, opens the settings, saves or
// accepts, in the languages haex-vault knows banners in. Rust puts this file in front of
// consent.js inside one function (consent.rs), so the names below are that script's own and the
// page sees none of them.
/* eslint-disable no-unused-vars */

// The reject buttons of the consent platforms, by their own ids and classes. Only identifiers
// that belong to a platform are listed: a button by its title or words could be on any page, so
// those are only taken inside a banner (see `look`).
const KNOWN = [
  '#onetrust-reject-all-handler',
  '.ot-pc-refuse-all-handler',
  '#CybotCookiebotDialogBodyButtonDecline',
  '#didomi-notice-disagree-button',
  'button[data-testid="uc-deny-all-button"]',
  '#cookiescript_reject',
  '.cky-btn-reject',
  '.cmplz-deny',
  '.iubenda-cs-reject-btn',
  '.osano-cmp-deny',
  '#cn-refuse-cookie',
  '.cc-deny',
  '.cn-decline',
  '._brlbs-refuse-btn',
  '[data-cookiefirst-action="reject"]',
  '.qc-cmp2-summary-buttons button[mode="secondary"]',
  '#truste-consent-required',
  '.sp_choice_type_REJECT_ALL',
]

// What a button says that rejects: phrases that say it by themselves, and single words that say
// it when they are all the button says.
const REJECT_PHRASES = [
  'alle ablehnen',
  'alles ablehnen',
  'alle cookies ablehnen',
  'nur notwendige',
  'nur erforderliche',
  'nur essenzielle',
  'nur essentielle',
  'nur technisch notwendige',
  'ohne zustimmung',
  'weiter ohne akzeptieren',
  'weiter ohne zustimmen',
  'nicht zustimmen',
  'alle verweigern',
  'reject all',
  'reject non-essential',
  'reject optional',
  'reject additional',
  'decline all',
  'decline optional',
  'deny all',
  'refuse all',
  'only necessary',
  'necessary only',
  'only essential',
  'essential only',
  'only required',
  'required only',
  'continue without accepting',
  'continue without agreeing',
  'do not accept',
  'i disagree',
  'tout refuser',
  'refuser tout',
  'continuer sans accepter',
  'uniquement nécessaires',
  'seulement nécessaires',
  'rechazar todo',
  'rechazar todas',
  'continuar sin aceptar',
  'solo necesarias',
  'solo esenciales',
  'rifiuta tutto',
  'rifiuta tutti',
  'solo necessari',
  'continua senza accettare',
  'alles weigeren',
  'alle weigeren',
  'alleen noodzakelijke',
  'alleen functionele',
  'doorgaan zonder accepteren',
  'rejeitar tudo',
  'rejeitar todos',
  'apenas necessários',
  'somente necessários',
  'continuar sem aceitar',
  'odrzuć wszystkie',
  'odrzuć wszystko',
  'tylko niezbędne',
  'avvisa alla',
  'avslå alle',
  'afvis alle',
]
const REJECT_WORDS = [
  'ablehnen',
  'verweigern',
  'reject',
  'decline',
  'deny',
  'refuse',
  'disagree',
  'refuser',
  'rechazar',
  'rifiuta',
  'weigeren',
  'rejeitar',
  'odrzuć',
  'avvisa',
  'avslå',
  'afvis',
]
// What opens the choices of a banner that has no button to reject at once.
const SETTINGS_WORDS = [
  'einstellungen',
  'anpassen',
  'individuell',
  'weitere optionen',
  'mehr optionen',
  'settings',
  'manage',
  'preferences',
  'customize',
  'customise',
  'more options',
  'paramétrer',
  'personnaliser',
  'gérer',
  'préférences',
  'configurar',
  'personalizar',
  'gestionar',
  'ajustes',
  'impostazioni',
  'gestisci',
  'personalizza',
  'instellingen',
  'voorkeuren',
  'beheren',
  'definições',
  'configurações',
  'gerir',
]
// What saves the choices of a panel, once every optional one was declined.
const SAVE_PHRASES = [
  'einstellungen anwenden',
  'einstellungen speichern',
  'auswahl speichern',
  'auswahl bestätigen',
  'auswahl übernehmen',
  'einstellungen übernehmen',
  'speichern',
  'bestätigen',
  'übernehmen',
  'save settings',
  'save choices',
  'save preferences',
  'save my choices',
  'save and exit',
  'save & exit',
  'confirm my choices',
  'confirm choices',
  'confirm selection',
  'apply settings',
  'save',
  'confirm',
  'enregistrer',
  'confirmer mes choix',
  'valider mes choix',
  'sauvegarder',
  'guardar',
  'confirmar mis opciones',
  'confirmar selección',
  'salva',
  'salva le preferenze',
  'conferma le mie scelte',
  'opslaan',
  'keuze bevestigen',
  'salvar',
  'confirmar escolhas',
]
// A button that says any of these accepts; it is never a save button.
const ACCEPTS =
  /akzeptier|zustimm|einwillig|erlaub|alle auswählen|accept|agree|allow|select all|accepter|aceptar|accetta|accepteren|aceitar/i
// A choice that cannot be declined: it is what the page needs to work.
const NEEDED =
  /notwendig|erforderlich|essenzi|essentiell|technisch|required|necessary|essential|strictly|nécessaire|necesari|necessari|noodzakelijk|obrigat/i
// "Non-essential", "nicht notwendige": the same words, but for the choices that are optional.
// Whatever one of those names is taken out before NEEDED looks at a label.
const NOT_NEEDED = new RegExp(
  `(?:\\bnon|\\bnot|\\bun|\\bno|\\bnicht|\\bkeine?|\\bniet|\\bgeen|\\bnão|\\bpas|\\bsin)[-\\s]*(?:${NEEDED.source})\\w*`,
  'gi',
)
const needed = (label) => NEEDED.test(label.replace(NOT_NEEDED, ' '))
// Something that talks about cookies; the id or class of something that may be a banner. Words
// that only say "privacy" or "tracking" are not enough: a dialog about those (a permission, a
// policy that changed) may have a "decline" button that is none of ours to press.
const ABOUT_COOKIES =
  /cookie|ciasteczk|consent|einwilligung|toestemming|gdpr|dsgvo|rodo/i
const BANNER_NAME =
  /cookie|consent|gdpr|dsgvo|cmp|privacy|onetrust|didomi|usercentrics|borlabs|cky|truste|sp[-_]?message|cc[-_]?(window|banner)|klaro|osano|iubenda|termly|qc-cmp|banner|notice|popup|modal|overlay|dialog/i
const CONTROLS =
  'button, [role="button"], a, input[type="button"], input[type="submit"]'
