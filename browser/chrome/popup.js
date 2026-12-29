const api = globalThis.browser ?? chrome;
const labels = {
  de:["Login auswählen","Bestätige die Auswahl in WyrmVault.","Ein eindeutiges Anmeldeformular fehlt.","Tab und WyrmVault-Verbindung prüfen."],
  en:["Choose login","Confirm your choice in WyrmVault.","No unambiguous login form found.","Check the tab and WyrmVault connection."],
  fr:["Choisir un compte","Confirmez votre choix dans WyrmVault.","Formulaire de connexion absent ou ambigu.","Vérifiez l’onglet et la connexion à WyrmVault."],
  es:["Elegir cuenta","Confirma tu elección en WyrmVault.","Falta un formulario de acceso inequívoco.","Revisa la pestaña y la conexión a WyrmVault."],
  it:["Scegli account","Conferma la scelta in WyrmVault.","Modulo di accesso assente o ambiguo.","Verifica la scheda e la connessione a WyrmVault."],
  pt:["Escolher conta","Confirme a seleção no WyrmVault.","Formulário de acesso ausente ou ambíguo.","Verifique a aba e a conexão ao WyrmVault."],
  nl:["Account kiezen","Bevestig je keuze in WyrmVault.","Geen eenduidig inlogformulier gevonden.","Controleer het tabblad en de verbinding met WyrmVault."],
  pl:["Wybierz konto","Potwierdź wybór w WyrmVault.","Brak jednoznacznego formularza logowania.","Sprawdź kartę i połączenie z WyrmVault."],
  cs:["Vybrat účet","Potvrďte výběr ve WyrmVault.","Chybí jednoznačný přihlašovací formulář.","Zkontrolujte kartu a spojení s WyrmVault."],
  ro:["Alege contul","Confirmă alegerea în WyrmVault.","Formular de autentificare absent sau ambiguu.","Verifică fila și conexiunea cu WyrmVault."],
  sv:["Välj konto","Bekräfta ditt val i WyrmVault.","Inget entydigt inloggningsformulär hittades.","Kontrollera fliken och anslutningen till WyrmVault."],
  uk:["Вибрати обліковий запис","Підтвердьте вибір у WyrmVault.","Форма входу відсутня або неоднозначна.","Перевірте вкладку та з’єднання з WyrmVault."]
};
const [choose,info,missing,failed] = labels[api.i18n.getUILanguage().split("-")[0]] ?? labels.en;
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
