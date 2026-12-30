const api = globalThis.browser ?? chrome;
const labels = {
  de:["Login auswählen","Bestätige die Auswahl in WyrmVault.","Ein eindeutiges Anmeldeformular fehlt.","Tab und WyrmVault-Verbindung prüfen.","Passkeys in WyrmVault speichern und benutzen. Dafür läuft die Erweiterung auf allen Seiten mit."],
  en:["Choose login","Confirm your choice in WyrmVault.","No unambiguous login form found.","Check the tab and WyrmVault connection.","Save and use passkeys in WyrmVault. For this the extension runs on every site."],
  fr:["Choisir un compte","Confirmez votre choix dans WyrmVault.","Formulaire de connexion absent ou ambigu.","Vérifiez l’onglet et la connexion à WyrmVault.","Enregistrer et utiliser des clés d’accès dans WyrmVault. L’extension s’exécute alors sur tous les sites."],
  es:["Elegir cuenta","Confirma tu elección en WyrmVault.","Falta un formulario de acceso inequívoco.","Revisa la pestaña y la conexión a WyrmVault.","Guardar y usar claves de acceso en WyrmVault. Para ello la extensión se ejecuta en todos los sitios."],
  it:["Scegli account","Conferma la scelta in WyrmVault.","Modulo di accesso assente o ambiguo.","Verifica la scheda e la connessione a WyrmVault.","Salva e usa le passkey in WyrmVault. Per questo l’estensione è attiva su tutti i siti."],
  pt:["Escolher conta","Confirme a seleção no WyrmVault.","Formulário de acesso ausente ou ambíguo.","Verifique a aba e a conexão ao WyrmVault.","Guardar e usar chaves de acesso no WyrmVault. Para isso a extensão funciona em todos os sites."],
  nl:["Account kiezen","Bevestig je keuze in WyrmVault.","Geen eenduidig inlogformulier gevonden.","Controleer het tabblad en de verbinding met WyrmVault.","Passkeys opslaan en gebruiken in WyrmVault. Daarvoor draait de extensie op alle sites."],
  pl:["Wybierz konto","Potwierdź wybór w WyrmVault.","Brak jednoznacznego formularza logowania.","Sprawdź kartę i połączenie z WyrmVault.","Zapisuj klucze dostępu w WyrmVault i używaj ich. Rozszerzenie działa wtedy na wszystkich stronach."],
  cs:["Vybrat účet","Potvrďte výběr ve WyrmVault.","Chybí jednoznačný přihlašovací formulář.","Zkontrolujte kartu a spojení s WyrmVault.","Ukládat a používat přístupové klíče ve WyrmVault. Rozšíření pak běží na všech stránkách."],
  ro:["Alege contul","Confirmă alegerea în WyrmVault.","Formular de autentificare absent sau ambiguu.","Verifică fila și conexiunea cu WyrmVault.","Salvează și folosește chei de acces în WyrmVault. Pentru asta extensia rulează pe toate site-urile."],
  sv:["Välj konto","Bekräfta ditt val i WyrmVault.","Inget entydigt inloggningsformulär hittades.","Kontrollera fliken och anslutningen till WyrmVault.","Spara och använd nycklar i WyrmVault. Då körs tillägget på alla webbplatser."],
  uk:["Вибрати обліковий запис","Підтвердьте вибір у WyrmVault.","Форма входу відсутня або неоднозначна.","Перевірте вкладку та з’єднання з WyrmVault.","Зберігати й використовувати ключі доступу у WyrmVault. Для цього розширення працює на всіх сайтах."]
};
const [choose,info,missing,failed,passkeys] = labels[api.i18n.getUILanguage().split("-")[0]] ?? labels.en;
const button = document.querySelector("button");
const statusLine = document.querySelector("p");
button.textContent = choose;
async function setup() {
  const [tab] = await api.tabs.query({active:true,currentWindow:true});
  if (!tab.url?.startsWith("https://")) {
    document.querySelector("#origin").textContent = "HTTPS";
    statusLine.textContent = failed;
    return;
  }
  const id = tab.id;
  document.querySelector("#origin").textContent = new URL(tab.url).origin;
  const badge = await api.action.getBadgeText({tabId:id});
  statusLine.textContent = ({"?":missing,"!":failed,"✓":"✓ WyrmVault"})[badge] ?? info;
  button.disabled = false;
  button.onclick = async () => {
    button.disabled = true;
    if (await api.runtime.sendMessage({id}).catch(() => false)) window.close();
    else { statusLine.textContent = failed; button.disabled = false; }
  };
}
setup().catch(() => { statusLine.textContent = failed; });
const EVERYWHERE = {origins:["https://*/*"]};
const box = document.querySelector("#passkeys");
box.nextElementSibling.textContent = passkeys;
api.scripting.getRegisteredContentScripts({ids:["passkey-page"]}).then(on => { box.checked = on.length > 0; });
box.onchange = async () => {
  // Der Browser fragt selbst noch einmal nach.
  const may = box.checked && await api.permissions.request(EVERYWHERE);
  box.checked = may && await api.runtime.sendMessage({passkeys:true});
  if (!box.checked) {
    await api.runtime.sendMessage({passkeys:false});
    await api.permissions.remove(EVERYWHERE);
  }
};
