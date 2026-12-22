//! English -> Turkish strings for the Welcome window and the tutorial. See `i18n/tr.rs` for the rules.

pub static TABLE: &[(&str, &str)] = &[
    // ---- Welcome window ----
    ("Welcome", "Hoş Geldiniz"),
    ("welcome", "hoş geldiniz"),
    ("Welcome Window", "Hoş Geldiniz Penceresi"),
    ("Welcome to RetroProc", "RetroProc'a hoş geldiniz"),
    ("Start the Tutorial", "Öğreticiyi Başlat"),
    ("Lessons", "Dersler"),
    ("Close", "Kapat"),
    ("Next Tip", "Sonraki İpucu"),
    ("Did you know...", "Biliyor muydunuz?"),
    ("Files that you open or save are listed here.", "Açtığınız ve kaydettiğiniz dosyalar burada listelenir."),
    ("Show this window at startup", "Bu pencereyi açılışta göster"),
    // ---- Tips ----
    ("F2 renames a label or variable everywhere while you type.", "F2, bir etiketin ya da değişkenin adını siz yazarken her yerde değiştirir."),
    ("Shift+F9 sets a breakpoint with a condition, such as CX == 0.", "Shift+F9, CX == 0 gibi bir koşulu olan kesme noktası koyar."),
    ("Type com on an empty line and press Tab to insert a whole program.", "Boş bir satıra com yazıp Tab'a basınca bütün bir program iskeleti eklenir."),
    ("Step Back takes back the last instruction, with its registers and memory.", "Geri Adım, son komutu yazmaçları ve belleğiyle birlikte geri alır."),
    ("F4 replays how the code in the tab was written.", "F4, sekmedeki kodun nasıl yazıldığını baştan oynatır."),
    ("Rest the mouse on an instruction to read what it does.", "Bir komutun ne yaptığını okumak için fareyi üstünde bekletin."),
    ("Alt+Enter offers a quick fix for the line, such as adding BYTE PTR.", "Alt+Enter, satır için BYTE PTR eklemek gibi hızlı bir düzeltme önerir."),
    ("Ctrl+K turns the selected lines into comments and back.", "Ctrl+K, seçili satırları yoruma çevirir, yorumsa geri açar."),
    ("Alt+Shift+F lines up the code. The program keeps its bytes.", "Alt+Shift+F kodu hizalar. Programın baytları değişmez."),
    ("Ctrl+Shift+P opens a list of every command.", "Ctrl+Shift+P bütün komutların listesini açar."),
    (
        "View > Addresses and Bytes On/Off shows the machine code next to each line.",
        "Görünüm > Adresler ve Baytlar Aç/Kapat, her satırın yanında makine kodunu gösterir.",
    ),
    ("A program that ends with RET or INT 20h does not run on into its data.", "RET ya da INT 20h ile biten program, verisinin içine doğru çalışmaya devam etmez."),
    // ---- Tutorial ----
    ("Step {} of {}: {}", "Adım {} / {}: {}"),
    ("Skip This Step", "Bu Adımı Atla"),
    ("End the Tutorial", "Öğreticiyi Bitir"),
    ("Open the Lessons", "Dersleri Aç"),
    ("Write an instruction", "Bir komut yazın"),
    (
        "A program is a list of instructions, one on each line. The processor runs them from top to bottom.\n\nType this on the empty line 2:\n\nmov ax, 5\n\nMOV copies the value on the right into the place on the left. AX is a register: a small store of 16 bits inside the processor.\n\norg 100h says where the program starts in memory, and ret ends it.",
        "Program, her satırda bir komut olan bir listedir. İşlemci bunları yukarıdan aşağıya çalıştırır.\n\nBoş olan 2. satıra şunu yazın:\n\nmov ax, 5\n\nMOV, sağdaki değeri soldaki yere kopyalar. AX bir yazmaçtır: işlemcinin içinde 16 bitlik küçük bir saklama yeri.\n\norg 100h programın bellekte nereden başladığını söyler, ret ise programı bitirir.",
    ),
    (
        "The processor cannot read text. Compiling turns each instruction into bytes: mov ax, 5 becomes B8 05 00.\n\nPress Compile. The box below the editor shows how many bytes the program has, or what is wrong with it.",
        "İşlemci metin okuyamaz. Derlemek, her komutu baytlara çevirir: mov ax, 5 komutu B8 05 00 olur.\n\nDerle düğmesine basın. Editörün altındaki kutu programın kaç bayt olduğunu ya da neyin yanlış olduğunu gösterir.",
    ),
    ("Fix an error", "Bir hatayı düzeltin"),
    (
        "Line 3 is new and has an error. The code is checked while you type, so the line has a red mark and the box below says what is wrong.\n\nBL is the lower half of BX. It holds one byte, 0 to 255, and 300 does not fit.\n\nChange 300 to 30.",
        "3. satır yeni eklendi ve hatalı. Kod siz yazarken denetlenir; bu yüzden satırda kırmızı işaret var ve alttaki kutu sorunu yazıyor.\n\nBL, BX'in alt yarısıdır. Bir bayt tutar (0-255), 300 sığmaz.\n\n300'ü 30 yapın.",
    ),
    ("Open the emulator", "Emülatörü açın"),
    (
        "The emulator is an 8086 made of software. It shows what a real chip hides.\n\nPress Emulate, or the F5 key. You will see the registers on the left, the memory in the middle and your program on the right.\n\nThe yellow line is the next one to run. It has not run yet.",
        "Emülatör, yazılımla yapılmış bir 8086'dır. Gerçek yongada göremediklerinizi gösterir.\n\nÖykün düğmesine ya da F5'e basın. Solda yazmaçları, ortada belleği, sağda programınızı göreceksiniz.\n\nSarı satır sıradaki komuttur, henüz çalışmamıştır.",
    ),
    ("Run one instruction", "Tek komut çalıştırın"),
    (
        "Press Step Forward. Only the yellow line runs.\n\nWatch two registers on the left. AX becomes 0005. IP goes from 0100 to 0103: it holds the address of the next instruction, and this one was 3 bytes long.",
        "İleri Adım düğmesine basın. Yalnız sarı satır çalışır.\n\nSoldaki iki yazmaca bakın. AX 0005 olur. IP ise 0100'den 0103'e geçer: sıradaki komutun adresini tutar, bu komut da 3 bayttı.",
    ),
    ("Read a hexadecimal number", "Onaltılık sayıyı okuyun"),
    (
        "Press Step Forward again. This time mov bl, 30 runs.\n\nThe L box of BX shows 1E, not 30. The emulator writes numbers in hexadecimal, with 16 digits from 0 to F: 1E is 1 x 16 + 14 = 30.\n\nThe editor shows the same conversion at the end of the line.",
        "Yeniden İleri Adım'a basın. Bu kez mov bl, 30 çalışır.\n\nBX'in L kutusunda 30 değil 1E yazar. Emülatör sayıları onaltılık yazar, 0'dan F'ye 16 rakam vardır: 1E = 1 x 16 + 14 = 30.\n\nEditör de aynı dönüşümü satırın sonunda gösterir.",
    ),
    ("Go back", "Geri dönün"),
    (
        "Press Step Back. The last instruction is undone: BL is 00 again and IP points to mov bl, 30.\n\nA real processor cannot do this. Use it when you missed what an instruction changed.",
        "Geri Adım düğmesine basın. Son komut geri alınır: BL yeniden 00 olur, IP de mov bl, 30 komutunu gösterir.\n\nGerçek işlemci bunu yapamaz. Bir komutun neyi değiştirdiğini kaçırdığınızda kullanın.",
    ),
    ("Stop at a line", "Bir satırda durun"),
    (
        "Nobody steps through a long program line by line. A breakpoint stops it where you want to look.\n\nClick the line number 4: a red dot appears. Then press F5.\n\nThe lines above run at full speed, and the program waits before it runs ret.",
        "Uzun bir programda satır satır ilerlenmez. Kesme noktası, programı bakmak istediğiniz yerde durdurur.\n\n4 numaralı satırın numarasına tıklayın, kırmızı bir nokta çıkar. Sonra F5'e basın.\n\nÜstteki satırlar tam hızda çalışır, program ret'i çalıştırmadan önce bekler.",
    ),
    ("Use a device", "Bir aygıt kullanın"),
    (
        "A program talks to devices through numbered ports, and OUT sends a value to one. The LED display listens on port 199.\n\nAdd this line above ret:\n\nout 199, ax\n\nThen press Emulate, and Run in the emulator. The display opens and shows 5, the value of AX.",
        "Program, aygıtlarla numaralı portlar üzerinden konuşur; OUT bir porta değer gönderir. LED ekran 199 numaralı portu dinler.\n\nret satırının üstüne şunu ekleyin:\n\nout 199, ax\n\nSonra Öykün'e, emülatörde de Çalıştır'a basın. Ekran açılır ve AX'in değeri olan 5'i gösterir.",
    ),
    ("Write on the screen", "Ekrana yazın"),
    (
        "INT calls a service that is already in the computer. INT 10h is the screen: AH chooses the service (0Eh prints one character) and AL holds the character.\n\nAdd these lines above ret:\n\nmov ah, 0Eh\nmov al, 'A'\nint 10h\n\nPress Emulate, then Run. The screen opens and shows the letter.",
        "INT, bilgisayarda hazır bulunan bir hizmeti çağırır. INT 10h ekrandır: AH hizmeti seçer (0Eh tek karakter yazar), AL karakteri tutar.\n\nret satırının üstüne şunları ekleyin:\n\nmov ah, 0Eh\nmov al, 'A'\nint 10h\n\nÖykün'e, sonra Çalıştır'a basın. Ekran açılır ve harfi gösterir.",
    ),
    ("Done!", "Bitti!"),
    (
        "You can write, compile, run and debug a program now.\n\nGood next steps:\n- Rest the mouse on an instruction in the editor to read what it does.\n- Try the programs under Examples in the toolbar.\n- The lessons go on with memory, arrays and procedures.",
        "Artık bir programı yazabiliyor, derleyebiliyor, çalıştırabiliyor ve hatasını ayıklayabiliyorsunuz.\n\nBundan sonra:\n- Ne yaptığını okumak için fareyi editördeki bir komutun üstünde bekletin.\n- Araç çubuğundaki Örnekler'den programları deneyin.\n- Dersler bellek, diziler ve yordamlarla devam eder.",
    ),
];
