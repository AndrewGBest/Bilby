// The words of Crumpet Store's sign-in page in its twelve languages, and the little that
// joins the page to seal.js: read what came after "#", show the two steps, and on
// "Send" seal the code and go on to the TV.

'use strict';

// In order: the title, the opening line, step one, its button, what GOG shows
// afterwards, step two, what the box is for, the button, "that is not the address",
// "this page was not opened from your TV", and what happens to what is pasted.
const WORDS = {
 "en": [
  "Sign in to GOG for your TV",
  "Crumpet Store on your TV asked for this. Go on only if you scanned this code from your own TV's screen just now. Two steps:",
  "1. Sign in to GOG",
  "Open GOG's sign-in",
  "When you have signed in, GOG shows an empty page. Copy that page's address, come back here and paste it below.",
  "2. Paste the address",
  "Paste the address of GOG's empty page",
  "Send to the TV",
  "That is not the address GOG's sign-in ends at. It has “code=” in it.",
  "This page was not opened from the code on your TV, or the code is from too long ago. Scan it again.",
  "Nothing you paste is sent to this page's server. It is sealed in your browser with a key that was shown only in the code on your TV's screen, then handed to your TV on your home network."
 ],
 "es": [
  "Inicia sesión en GOG para tu televisor",
  "Crumpet Store, en tu televisor, lo ha pedido. Continúa solo si acabas de escanear este código en la pantalla de tu propio televisor. Dos pasos:",
  "1. Inicia sesión en GOG",
  "Abrir el inicio de sesión de GOG",
  "Cuando hayas iniciado sesión, GOG muestra una página vacía. Copia la dirección de esa página, vuelve aquí y pégala abajo.",
  "2. Pega la dirección",
  "Pega la dirección de la página vacía de GOG",
  "Enviar al televisor",
  "Esa no es la dirección en la que termina el inicio de sesión de GOG. Contiene «code=».",
  "Esta página no se abrió desde el código de tu televisor, o el código es de hace demasiado tiempo. Escanéalo de nuevo.",
  "Nada de lo que pegues se envía al servidor de esta página. Se sella en tu navegador con una clave que solo se mostró en el código de la pantalla de tu televisor y luego se entrega a tu televisor en tu red doméstica."
 ],
 "fr": [
  "Connectez-vous à GOG pour votre téléviseur",
  "Crumpet Store, sur votre téléviseur, l'a demandé. Ne continuez que si vous venez de scanner ce code sur l'écran de votre propre téléviseur. Deux étapes :",
  "1. Connectez-vous à GOG",
  "Ouvrir la connexion à GOG",
  "Une fois connecté, GOG affiche une page vide. Copiez l'adresse de cette page, revenez ici et collez-la ci-dessous.",
  "2. Collez l'adresse",
  "Collez l'adresse de la page vide de GOG",
  "Envoyer au téléviseur",
  "Ce n'est pas l'adresse sur laquelle se termine la connexion à GOG. Elle contient « code= ».",
  "Cette page n'a pas été ouverte depuis le code de votre téléviseur, ou le code est trop ancien. Scannez-le à nouveau.",
  "Rien de ce que vous collez n'est envoyé au serveur de cette page. C'est scellé dans votre navigateur avec une clé qui n'a été montrée que dans le code affiché sur votre téléviseur, puis remis à votre téléviseur sur votre réseau domestique."
 ],
 "de": [
  "Bei GOG für deinen Fernseher anmelden",
  "Crumpet Store auf deinem Fernseher hat darum gebeten. Mach nur weiter, wenn du diesen Code gerade eben vom Bildschirm deines eigenen Fernsehers gescannt hast. Zwei Schritte:",
  "1. Bei GOG anmelden",
  "GOG-Anmeldung öffnen",
  "Nach der Anmeldung zeigt GOG eine leere Seite. Kopiere die Adresse dieser Seite, komm hierher zurück und füge sie unten ein.",
  "2. Adresse einfügen",
  "Adresse der leeren GOG-Seite einfügen",
  "An den Fernseher senden",
  "Das ist nicht die Adresse, bei der die GOG-Anmeldung endet. Sie enthält „code=“.",
  "Diese Seite wurde nicht über den Code auf deinem Fernseher geöffnet, oder der Code ist zu alt. Scanne ihn erneut.",
  "Nichts, was du einfügst, wird an den Server dieser Seite gesendet. Es wird in deinem Browser mit einem Schlüssel versiegelt, der nur im Code auf dem Bildschirm deines Fernsehers zu sehen war, und dann in deinem Heimnetz an deinen Fernseher übergeben."
 ],
 "pt": [
  "Inicie sessão no GOG para a sua TV",
  "O Crumpet Store na sua TV pediu isto. Continue apenas se acabou de ler este código no ecrã da sua própria TV. Dois passos:",
  "1. Inicie sessão no GOG",
  "Abrir o início de sessão do GOG",
  "Depois de iniciar sessão, o GOG mostra uma página vazia. Copie o endereço dessa página, volte aqui e cole-o abaixo.",
  "2. Cole o endereço",
  "Cole o endereço da página vazia do GOG",
  "Enviar para a TV",
  "Esse não é o endereço em que termina o início de sessão do GOG. Contém «code=».",
  "Esta página não foi aberta a partir do código na sua TV, ou o código é demasiado antigo. Leia-o novamente.",
  "Nada do que colar é enviado para o servidor desta página. É selado no seu navegador com uma chave que só foi mostrada no código no ecrã da sua TV e depois entregue à sua TV na sua rede doméstica."
 ],
 "it": [
  "Accedi a GOG per la tua TV",
  "Lo ha chiesto Crumpet Store sulla tua TV. Continua solo se hai appena scansionato questo codice dallo schermo della tua TV. Due passaggi:",
  "1. Accedi a GOG",
  "Apri l'accesso a GOG",
  "Dopo l'accesso, GOG mostra una pagina vuota. Copia l'indirizzo di quella pagina, torna qui e incollalo sotto.",
  "2. Incolla l'indirizzo",
  "Incolla l'indirizzo della pagina vuota di GOG",
  "Invia alla TV",
  "Non è l'indirizzo a cui termina l'accesso a GOG. Contiene «code=».",
  "Questa pagina non è stata aperta dal codice sulla tua TV, oppure il codice è troppo vecchio. Scansionalo di nuovo.",
  "Niente di ciò che incolli viene inviato al server di questa pagina. Viene sigillato nel tuo browser con una chiave mostrata solo nel codice sullo schermo della tua TV e poi consegnato alla tua TV sulla rete di casa."
 ],
 "ru": [
  "Вход в GOG для вашего телевизора",
  "Об этом попросил Crumpet Store на вашем телевизоре. Продолжайте, только если вы только что отсканировали этот код с экрана своего телевизора. Два шага:",
  "1. Войдите в GOG",
  "Открыть вход в GOG",
  "После входа GOG покажет пустую страницу. Скопируйте адрес этой страницы, вернитесь сюда и вставьте его ниже.",
  "2. Вставьте адрес",
  "Вставьте адрес пустой страницы GOG",
  "Отправить на телевизор",
  "Это не тот адрес, на котором заканчивается вход в GOG. В нём есть «code=».",
  "Эта страница открыта не по коду с вашего телевизора, или код слишком старый. Отсканируйте его снова.",
  "Ничего из вставленного не отправляется на сервер этой страницы. Оно запечатывается в вашем браузере ключом, который был показан только в коде на экране вашего телевизора, и передаётся телевизору в домашней сети."
 ],
 "zh": [
  "为你的电视登录 GOG",
  "你电视上的 Crumpet Store 请求进行此操作。只有在你刚刚从自己电视的屏幕上扫描了这个二维码时才继续。分两步：",
  "1. 登录 GOG",
  "打开 GOG 登录页面",
  "登录后，GOG 会显示一个空白页面。复制该页面的地址，回到这里并粘贴在下面。",
  "2. 粘贴地址",
  "粘贴 GOG 空白页面的地址",
  "发送到电视",
  "这不是 GOG 登录结束时的地址。那个地址里有“code=”。",
  "此页面不是通过你电视上的二维码打开的，或者二维码已过期。请重新扫描。",
  "你粘贴的内容不会发送到此页面的服务器。它会在你的浏览器中用仅在你电视屏幕上的二维码里出现过的密钥加密，然后在家庭网络中交给你的电视。"
 ],
 "ja": [
  "テレビ用に GOG にサインイン",
  "テレビの Crumpet Store からの依頼です。ご自分のテレビの画面からこのコードを今読み取った場合にのみ進めてください。手順は 2 つです。",
  "1. GOG にサインイン",
  "GOG のサインインを開く",
  "サインインすると、GOG は空白のページを表示します。そのページのアドレスをコピーし、ここに戻って下に貼り付けてください。",
  "2. アドレスを貼り付け",
  "GOG の空白ページのアドレスを貼り付け",
  "テレビに送信",
  "それは GOG のサインインが終わるアドレスではありません。「code=」が含まれているはずです。",
  "このページはテレビのコードから開かれていないか、コードが古すぎます。もう一度読み取ってください。",
  "貼り付けた内容がこのページのサーバーに送られることはありません。テレビの画面のコードにだけ表示された鍵でブラウザー内で封をし、家庭内ネットワークでテレビに渡します。"
 ],
 "ko": [
  "TV용 GOG 로그인",
  "TV의 Crumpet Store가 요청했습니다. 방금 본인 TV 화면에서 이 코드를 스캔한 경우에만 계속하세요. 두 단계입니다.",
  "1. GOG에 로그인",
  "GOG 로그인 열기",
  "로그인하면 GOG가 빈 페이지를 보여 줍니다. 그 페이지의 주소를 복사한 뒤 여기로 돌아와 아래에 붙여 넣으세요.",
  "2. 주소 붙여넣기",
  "GOG 빈 페이지의 주소 붙여넣기",
  "TV로 보내기",
  "GOG 로그인이 끝나는 주소가 아닙니다. 그 주소에는 “code=”가 들어 있습니다.",
  "이 페이지가 TV의 코드로 열리지 않았거나 코드가 너무 오래되었습니다. 다시 스캔하세요.",
  "붙여 넣은 내용은 이 페이지의 서버로 보내지 않습니다. TV 화면의 코드에만 표시된 키로 브라우저에서 봉인한 뒤 가정 내 네트워크에서 TV에 전달합니다."
 ],
 "hi": [
  "अपने टीवी के लिए GOG में साइन इन करें",
  "आपके टीवी के Crumpet Store ने यह माँगा है। तभी आगे बढ़ें जब आपने यह कोड अभी-अभी अपने ही टीवी की स्क्रीन से स्कैन किया हो। दो चरण:",
  "1. GOG में साइन इन करें",
  "GOG का साइन-इन खोलें",
  "साइन इन करने के बाद GOG एक खाली पेज दिखाता है। उस पेज का पता कॉपी करें, यहाँ वापस आएँ और नीचे पेस्ट करें।",
  "2. पता पेस्ट करें",
  "GOG के खाली पेज का पता पेस्ट करें",
  "टीवी को भेजें",
  "यह वह पता नहीं है जिस पर GOG का साइन-इन खत्म होता है। उसमें “code=” होता है।",
  "यह पेज आपके टीवी के कोड से नहीं खोला गया, या कोड बहुत पुराना है। उसे फिर से स्कैन करें।",
  "आप जो पेस्ट करते हैं वह इस पेज के सर्वर को नहीं भेजा जाता। उसे आपके ब्राउज़र में उस कुंजी से सील किया जाता है जो केवल आपके टीवी की स्क्रीन के कोड में दिखाई गई थी, फिर आपके घर के नेटवर्क पर आपके टीवी को दिया जाता है।"
 ],
 "ar": [
  "سجّل الدخول إلى GOG لتلفازك",
  "طلب ذلك Crumpet Store على تلفازك. تابع فقط إذا كنت قد مسحت هذا الرمز للتو من شاشة تلفازك أنت. خطوتان:",
  "1. سجّل الدخول إلى GOG",
  "فتح تسجيل الدخول إلى GOG",
  "بعد تسجيل الدخول يعرض GOG صفحة فارغة. انسخ عنوان تلك الصفحة، ثم عد إلى هنا والصقه أدناه.",
  "2. الصق العنوان",
  "الصق عنوان صفحة GOG الفارغة",
  "إرسال إلى التلفاز",
  "هذا ليس العنوان الذي ينتهي عنده تسجيل الدخول إلى GOG. يحتوي ذلك العنوان على «code=».",
  "لم تُفتح هذه الصفحة من الرمز على تلفازك، أو أن الرمز قديم جدًا. امسحه من جديد.",
  "لا يُرسل شيء مما تلصقه إلى خادم هذه الصفحة. يُختم في متصفحك بمفتاح لم يظهر إلا في الرمز على شاشة تلفازك، ثم يُسلَّم إلى تلفازك على شبكتك المنزلية."
 ]
};

(function () {
  // Inside another site's page this one does nothing: whoever framed it could lay
  // their own page over it and have the person paste a sign-in into theirs.
  const framed = (function () {
    try {
      return window.top !== window.self;
    } catch (e) {
      return true;
    }
  })();
  const want = framed ? null : asked(location.hash);
  const browsers = String((typeof navigator !== 'undefined' && navigator.language) || 'en').slice(0, 2);
  const language = (want && WORDS[want.language] && want.language) || (WORDS[browsers] ? browsers : 'en');
  const said = WORDS[language];
  document.documentElement.lang = language;
  if (language === 'ar') document.documentElement.dir = 'rtl';
  const put = (id, text) => (document.getElementById(id).textContent = text);
  put('title', said[0]);
  put('note', said[10]);
  if (!want) {
    put('wrong', said[9]);
    return;
  }
  put('intro', said[1]);
  put('one', said[2]);
  put('open', said[3]);
  put('after', said[4]);
  put('two', said[5]);
  put('send', said[7]);
  // Where the sealed code will go, shown so that it can be held against the TV: the
  // address alone, which needs no words.
  put('where', '\u2192 ' + want.to.replace(/\/[0-9a-f]{32}$/, ''));
  const pasted = document.getElementById('pasted');
  pasted.placeholder = said[6];
  pasted.setAttribute('aria-label', said[6]);
  document.getElementById('steps').hidden = false;
  document.getElementById('send').addEventListener('click', async () => {
    const code = codeIn(pasted.value);
    if (!code) {
      put('wrong', said[8]);
      return;
    }
    put('wrong', '');
    // Sealed here, in this browser; then on to the TV, which alone can open it.
    location.href = onward(want.to, await seal(want.key, code));
  });
})();
