//! The phase of the key benchmark that pages through CJK text: screens of it paged through
//! once, as text never shown, then from the top again, as text the screen has shown before.
//! Twice: through Japanese prose, which one Japanese font draws, and through ideographs that
//! change font every few characters, the costliest case for shaping. Each page's renderer work
//! is reported from the frames' counts (`frame_work`): the scene's time, the rows shaped,
//! reused and restored from the store of rows shown before (ADR 0274), the glyphs rasterized
//! and the bytes uploaded.
//! Reported only: nothing here is gated.
//!
//! Must not depend on: anything but the harness's own pacing, from the module above, and the
//! files it writes.

use std::io::Write as _;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::{FRAME_TIMEOUT, LOAD_TIMEOUT, Lcg, SETTLE_TIMEOUT, Scale, log_step, us_to_ms};
use crate::app::App;
use crate::files::TempDir;
use crate::report::{Report, percentile};

/// The file's lines, each of [`PER_LINE`] characters: more than the pages paged through show.
const LINES: usize = 6000;
const PER_LINE: usize = 60;

/// The ideographs the mixed text draws from, from U+4E00: so the first pass rasterizes glyphs
/// for many pages, as real text does.
const POOL: usize = 4000;

/// The kanji of JIS X 0208's first level, in its order (EUC-JP 0xB0A1 to 0xCFD3): the 2965 in
/// common use, which every Japanese font has.
const KANJI: &str = "\
    亜唖娃阿哀愛挨姶逢葵茜穐悪握渥旭葦芦鯵梓圧斡扱宛姐虻飴絢綾鮎或粟袷安庵按暗案闇鞍杏以伊位依偉囲夷\
    委威尉惟意慰易椅為畏異移維緯胃萎衣謂違遺医井亥域育郁磯一壱溢逸稲茨芋鰯允印咽員因姻引飲淫胤蔭院陰\
    隠韻吋右宇烏羽迂雨卯鵜窺丑碓臼渦嘘唄欝蔚鰻姥厩浦瓜閏噂云運雲荏餌叡営嬰影映曳栄永泳洩瑛盈穎頴英衛\
    詠鋭液疫益駅悦謁越閲榎厭円園堰奄宴延怨掩援沿演炎焔煙燕猿縁艶苑薗遠鉛鴛塩於汚甥凹央奥往応押旺横欧\
    殴王翁襖鴬鴎黄岡沖荻億屋憶臆桶牡乙俺卸恩温穏音下化仮何伽価佳加可嘉夏嫁家寡科暇果架歌河火珂禍禾稼\
    箇花苛茄荷華菓蝦課嘩貨迦過霞蚊俄峨我牙画臥芽蛾賀雅餓駕介会解回塊壊廻快怪悔恢懐戒拐改魁晦械海灰界\
    皆絵芥蟹開階貝凱劾外咳害崖慨概涯碍蓋街該鎧骸浬馨蛙垣柿蛎鈎劃嚇各廓拡撹格核殻獲確穫覚角赫較郭閣隔\
    革学岳楽額顎掛笠樫橿梶鰍潟割喝恰括活渇滑葛褐轄且鰹叶椛樺鞄株兜竃蒲釜鎌噛鴨栢茅萱粥刈苅瓦乾侃冠寒\
    刊勘勧巻喚堪姦完官寛干幹患感慣憾換敢柑桓棺款歓汗漢澗潅環甘監看竿管簡緩缶翰肝艦莞観諌貫還鑑間閑関\
    陥韓館舘丸含岸巌玩癌眼岩翫贋雁頑顔願企伎危喜器基奇嬉寄岐希幾忌揮机旗既期棋棄機帰毅気汽畿祈季稀紀\
    徽規記貴起軌輝飢騎鬼亀偽儀妓宜戯技擬欺犠疑祇義蟻誼議掬菊鞠吉吃喫桔橘詰砧杵黍却客脚虐逆丘久仇休及\
    吸宮弓急救朽求汲泣灸球究窮笈級糾給旧牛去居巨拒拠挙渠虚許距鋸漁禦魚亨享京供侠僑兇競共凶協匡卿叫喬\
    境峡強彊怯恐恭挟教橋況狂狭矯胸脅興蕎郷鏡響饗驚仰凝尭暁業局曲極玉桐粁僅勤均巾錦斤欣欽琴禁禽筋緊芹\
    菌衿襟謹近金吟銀九倶句区狗玖矩苦躯駆駈駒具愚虞喰空偶寓遇隅串櫛釧屑屈掘窟沓靴轡窪熊隈粂栗繰桑鍬勲\
    君薫訓群軍郡卦袈祁係傾刑兄啓圭珪型契形径恵慶慧憩掲携敬景桂渓畦稽系経継繋罫茎荊蛍計詣警軽頚鶏芸迎\
    鯨劇戟撃激隙桁傑欠決潔穴結血訣月件倹倦健兼券剣喧圏堅嫌建憲懸拳捲検権牽犬献研硯絹県肩見謙賢軒遣鍵\
    険顕験鹸元原厳幻弦減源玄現絃舷言諺限乎個古呼固姑孤己庫弧戸故枯湖狐糊袴股胡菰虎誇跨鈷雇顧鼓五互伍\
    午呉吾娯後御悟梧檎瑚碁語誤護醐乞鯉交佼侯候倖光公功効勾厚口向后喉坑垢好孔孝宏工巧巷幸広庚康弘恒慌\
    抗拘控攻昂晃更杭校梗構江洪浩港溝甲皇硬稿糠紅紘絞綱耕考肯肱腔膏航荒行衡講貢購郊酵鉱砿鋼閤降項香高\
    鴻剛劫号合壕拷濠豪轟麹克刻告国穀酷鵠黒獄漉腰甑忽惚骨狛込此頃今困坤墾婚恨懇昏昆根梱混痕紺艮魂些佐\
    叉唆嵯左差査沙瑳砂詐鎖裟坐座挫債催再最哉塞妻宰彩才採栽歳済災采犀砕砦祭斎細菜裁載際剤在材罪財冴坂\
    阪堺榊肴咲崎埼碕鷺作削咋搾昨朔柵窄策索錯桜鮭笹匙冊刷察拶撮擦札殺薩雑皐鯖捌錆鮫皿晒三傘参山惨撒散\
    桟燦珊産算纂蚕讃賛酸餐斬暫残仕仔伺使刺司史嗣四士始姉姿子屍市師志思指支孜斯施旨枝止死氏獅祉私糸紙\
    紫肢脂至視詞詩試誌諮資賜雌飼歯事似侍児字寺慈持時次滋治爾璽痔磁示而耳自蒔辞汐鹿式識鴫竺軸宍雫七叱\
    執失嫉室悉湿漆疾質実蔀篠偲柴芝屡蕊縞舎写射捨赦斜煮社紗者謝車遮蛇邪借勺尺杓灼爵酌釈錫若寂弱惹主取\
    守手朱殊狩珠種腫趣酒首儒受呪寿授樹綬需囚収周宗就州修愁拾洲秀秋終繍習臭舟蒐衆襲讐蹴輯週酋酬集醜什\
    住充十従戎柔汁渋獣縦重銃叔夙宿淑祝縮粛塾熟出術述俊峻春瞬竣舜駿准循旬楯殉淳準潤盾純巡遵醇順処初所\
    暑曙渚庶緒署書薯藷諸助叙女序徐恕鋤除傷償勝匠升召哨商唱嘗奨妾娼宵将小少尚庄床廠彰承抄招掌捷昇昌昭\
    晶松梢樟樵沼消渉湘焼焦照症省硝礁祥称章笑粧紹肖菖蒋蕉衝裳訟証詔詳象賞醤鉦鍾鐘障鞘上丈丞乗冗剰城場\
    壌嬢常情擾条杖浄状畳穣蒸譲醸錠嘱埴飾拭植殖燭織職色触食蝕辱尻伸信侵唇娠寝審心慎振新晋森榛浸深申疹\
    真神秦紳臣芯薪親診身辛進針震人仁刃塵壬尋甚尽腎訊迅陣靭笥諏須酢図厨逗吹垂帥推水炊睡粋翠衰遂酔錐錘\
    随瑞髄崇嵩数枢趨雛据杉椙菅頗雀裾澄摺寸世瀬畝是凄制勢姓征性成政整星晴棲栖正清牲生盛精聖声製西誠誓\
    請逝醒青静斉税脆隻席惜戚斥昔析石積籍績脊責赤跡蹟碩切拙接摂折設窃節説雪絶舌蝉仙先千占宣専尖川戦扇\
    撰栓栴泉浅洗染潜煎煽旋穿箭線繊羨腺舛船薦詮賎践選遷銭銑閃鮮前善漸然全禅繕膳糎噌塑岨措曾曽楚狙疏疎\
    礎祖租粗素組蘇訴阻遡鼠僧創双叢倉喪壮奏爽宋層匝惣想捜掃挿掻操早曹巣槍槽漕燥争痩相窓糟総綜聡草荘葬\
    蒼藻装走送遭鎗霜騒像増憎臓蔵贈造促側則即息捉束測足速俗属賊族続卒袖其揃存孫尊損村遜他多太汰詑唾堕\
    妥惰打柁舵楕陀駄騨体堆対耐岱帯待怠態戴替泰滞胎腿苔袋貸退逮隊黛鯛代台大第醍題鷹滝瀧卓啄宅托択拓沢\
    濯琢託鐸濁諾茸凧蛸只叩但達辰奪脱巽竪辿棚谷狸鱈樽誰丹単嘆坦担探旦歎淡湛炭短端箪綻耽胆蛋誕鍛団壇弾\
    断暖檀段男談値知地弛恥智池痴稚置致蜘遅馳築畜竹筑蓄逐秩窒茶嫡着中仲宙忠抽昼柱注虫衷註酎鋳駐樗瀦猪\
    苧著貯丁兆凋喋寵帖帳庁弔張彫徴懲挑暢朝潮牒町眺聴脹腸蝶調諜超跳銚長頂鳥勅捗直朕沈珍賃鎮陳津墜椎槌\
    追鎚痛通塚栂掴槻佃漬柘辻蔦綴鍔椿潰坪壷嬬紬爪吊釣鶴亭低停偵剃貞呈堤定帝底庭廷弟悌抵挺提梯汀碇禎程\
    締艇訂諦蹄逓邸鄭釘鼎泥摘擢敵滴的笛適鏑溺哲徹撤轍迭鉄典填天展店添纏甜貼転顛点伝殿澱田電兎吐堵塗妬\
    屠徒斗杜渡登菟賭途都鍍砥砺努度土奴怒倒党冬凍刀唐塔塘套宕島嶋悼投搭東桃梼棟盗淘湯涛灯燈当痘祷等答\
    筒糖統到董蕩藤討謄豆踏逃透鐙陶頭騰闘働動同堂導憧撞洞瞳童胴萄道銅峠鴇匿得徳涜特督禿篤毒独読栃橡凸\
    突椴届鳶苫寅酉瀞噸屯惇敦沌豚遁頓呑曇鈍奈那内乍凪薙謎灘捺鍋楢馴縄畷南楠軟難汝二尼弐迩匂賑肉虹廿日\
    乳入如尿韮任妊忍認濡禰祢寧葱猫熱年念捻撚燃粘乃廼之埜嚢悩濃納能脳膿農覗蚤巴把播覇杷波派琶破婆罵芭\
    馬俳廃拝排敗杯盃牌背肺輩配倍培媒梅楳煤狽買売賠陪這蝿秤矧萩伯剥博拍柏泊白箔粕舶薄迫曝漠爆縛莫駁麦\
    函箱硲箸肇筈櫨幡肌畑畠八鉢溌発醗髪伐罰抜筏閥鳩噺塙蛤隼伴判半反叛帆搬斑板氾汎版犯班畔繁般藩販範釆\
    煩頒飯挽晩番盤磐蕃蛮匪卑否妃庇彼悲扉批披斐比泌疲皮碑秘緋罷肥被誹費避非飛樋簸備尾微枇毘琵眉美鼻柊\
    稗匹疋髭彦膝菱肘弼必畢筆逼桧姫媛紐百謬俵彪標氷漂瓢票表評豹廟描病秒苗錨鋲蒜蛭鰭品彬斌浜瀕貧賓頻敏\
    瓶不付埠夫婦富冨布府怖扶敷斧普浮父符腐膚芙譜負賦赴阜附侮撫武舞葡蕪部封楓風葺蕗伏副復幅服福腹複覆\
    淵弗払沸仏物鮒分吻噴墳憤扮焚奮粉糞紛雰文聞丙併兵塀幣平弊柄並蔽閉陛米頁僻壁癖碧別瞥蔑箆偏変片篇編\
    辺返遍便勉娩弁鞭保舗鋪圃捕歩甫補輔穂募墓慕戊暮母簿菩倣俸包呆報奉宝峰峯崩庖抱捧放方朋法泡烹砲縫胞\
    芳萌蓬蜂褒訪豊邦鋒飽鳳鵬乏亡傍剖坊妨帽忘忙房暴望某棒冒紡肪膨謀貌貿鉾防吠頬北僕卜墨撲朴牧睦穆釦勃\
    没殆堀幌奔本翻凡盆摩磨魔麻埋妹昧枚毎哩槙幕膜枕鮪柾鱒桝亦俣又抹末沫迄侭繭麿万慢満漫蔓味未魅巳箕岬\
    密蜜湊蓑稔脈妙粍民眠務夢無牟矛霧鵡椋婿娘冥名命明盟迷銘鳴姪牝滅免棉綿緬面麺摸模茂妄孟毛猛盲網耗蒙\
    儲木黙目杢勿餅尤戻籾貰問悶紋門匁也冶夜爺耶野弥矢厄役約薬訳躍靖柳薮鑓愉愈油癒諭輸唯佑優勇友宥幽悠\
    憂揖有柚湧涌猶猷由祐裕誘遊邑郵雄融夕予余与誉輿預傭幼妖容庸揚揺擁曜楊様洋溶熔用窯羊耀葉蓉要謡踊遥\
    陽養慾抑欲沃浴翌翼淀羅螺裸来莱頼雷洛絡落酪乱卵嵐欄濫藍蘭覧利吏履李梨理璃痢裏裡里離陸律率立葎掠略\
    劉流溜琉留硫粒隆竜龍侶慮旅虜了亮僚両凌寮料梁涼猟療瞭稜糧良諒遼量陵領力緑倫厘林淋燐琳臨輪隣鱗麟瑠\
    塁涙累類令伶例冷励嶺怜玲礼苓鈴隷零霊麗齢暦歴列劣烈裂廉恋憐漣煉簾練聯蓮連錬呂魯櫓炉賂路露労婁廊弄\
    朗楼榔浪漏牢狼篭老聾蝋郎六麓禄肋録論倭和話歪賄脇惑枠鷲亙亘鰐詫藁蕨椀湾碗腕";

/// What a file's text is.
#[derive(Debug, Clone, Copy)]
enum Text {
    /// Japanese prose, which one Japanese font draws: of every 100 characters about 45
    /// hiragana, 35 kanji from [`KANJI`], 12 katakana and 8 of `ー`, `「` and `」`.
    Japanese,
    /// Ideographs drawn evenly from the first [`POOL`] from U+4E00. About half of them have no
    /// Japanese form, so on a Mac set to Japanese the font changes every two characters or so,
    /// between a Japanese font and a Chinese one, as in Chinese text: the costliest case for
    /// shaping.
    Mixed,
}

/// The numbers of each pass.
const PER_PASS: usize = 7;

/// Between pages: long enough that a page's frames, those that rasterize the glyphs left over
/// by the budget too, are done before the next key.
const PAGE_PACE: Duration = Duration::from_millis(250);

/// One pass's keys and frames.
#[derive(Default)]
struct Pass {
    latencies: Vec<f64>,
    /// Each frame's `frame_work`: the scene's microseconds, rows shaped, reused and restored,
    /// glyphs rasterized and bytes uploaded.
    frames: Vec<[f64; 6]>,
}

impl Pass {
    fn take(&mut self, timings: &Value) {
        let samples = timings["key_latency_us"].as_array().map(Vec::as_slice);
        (self.latencies).extend(samples.unwrap_or_default().iter().filter_map(us_to_ms));
        let frames = timings["frame_work"].as_array().map(Vec::as_slice);
        for frame in frames.unwrap_or_default() {
            let numbers: Vec<f64> = (frame.as_array().into_iter().flatten())
                .map(|value| value.as_u64().unwrap_or(0) as f64)
                .collect();
            let mut work = [0.0; 6];
            match numbers[..] {
                // A build from before the store counts no rows restored.
                [scene, shaped, reused, glyphs, bytes] => {
                    work = [scene, shaped, reused, 0.0, glyphs, bytes];
                }
                _ => work.iter_mut().zip(numbers).for_each(|(into, n)| *into = n),
            }
            self.frames.push(work);
        }
    }

    /// Over `pages` pages: the key p99 in milliseconds, then per page the scene's
    /// milliseconds, rows shaped, reused and restored, glyphs rasterized and KiB uploaded.
    fn numbers(&self, pages: usize) -> [f64; PER_PASS] {
        let sum = |index: usize| self.frames.iter().map(|work| work[index]).sum::<f64>();
        let per_page = |index: usize| sum(index) / pages.max(1) as f64;
        [
            percentile(&self.latencies, 99.0),
            per_page(0) / 1000.0,
            per_page(1),
            per_page(2),
            per_page(3),
            per_page(4),
            per_page(5) / 1024.0,
        ]
    }
}

/// Paging down through CJK text for the first time, as `cjk_page_first_*`, and again from the
/// top, as `cjk_page_back_*`: each pass's key p99, and per page the scene's time, the rows
/// shaped, reused and restored, the glyphs rasterized and the KiB uploaded. Through Japanese
/// prose, then through the mixed ideographs as `cjk_page_mixed_first_*` and
/// `cjk_page_mixed_back_*`. In two new processes at most for each.
pub(super) fn cjk_page(exe: &Path, scale: &Scale, report: &mut Report) -> Result<(), String> {
    log_step("paging through CJK text, then again");
    let dir = TempDir::new("cjk-page")
        .map_err(|e| format!("cannot create a temporary directory: {e}"))?;
    for (text, prefix) in [
        (Text::Japanese, "cjk_page"),
        (Text::Mixed, "cjk_page_mixed"),
    ] {
        let path = dir.file(&format!("{prefix}.txt"));
        write_cjk(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        let pages = (scale.keys / 8).max(2);
        let mut numbers: [Vec<f64>; 2 * PER_PASS] = Default::default();
        for _ in 0..scale.key_runs.min(2) {
            let mut app = App::start(exe, Some(&path))?;
            let measured = both_passes(&mut app, pages);
            app.stop();
            for (numbers, number) in numbers.iter_mut().zip(measured?) {
                numbers.push(number);
            }
        }
        let names = ["first", "back"].into_iter().flat_map(|pass| {
            [
                "p99_ms",
                "scene_ms",
                "rows_shaped",
                "rows_reused",
                "rows_restored",
                "glyphs",
                "kib",
            ]
            .map(|number| format!("{prefix}_{pass}_{number}"))
        });
        for (name, numbers) in names.zip(numbers) {
            report.add(&name, numbers);
        }
    }
    Ok(())
}

/// One process's numbers, in the order [`cjk_page`] names them.
fn both_passes(app: &mut App, pages: usize) -> Result<[f64; 2 * PER_PASS], String> {
    app.wait_until("loaded file", LOAD_TIMEOUT, |t| {
        t["load"]["done_us"].is_u64()
    })?;
    app.wait_until_judged(FRAME_TIMEOUT)?;
    // The first screen's frames are not the first pass's.
    thread::sleep(PAGE_PACE);
    app.timings()?;
    let first = paged(app, pages)?;
    if cursor(app)? == 0 {
        return Err("C-v did not move the cursor".to_owned());
    }
    app.send_keys("M-<")?;
    if cursor(app)? != 0 {
        return Err("M-< did not go to the top".to_owned());
    }
    thread::sleep(PAGE_PACE);
    app.timings()?;
    let back = paged(app, pages)?;
    let mut numbers = [0.0; 2 * PER_PASS];
    numbers[..PER_PASS].copy_from_slice(&first.numbers(pages));
    numbers[PER_PASS..].copy_from_slice(&back.numbers(pages));
    Ok(numbers)
}

/// Sends `pages` `C-v`s, one every [`PAGE_PACE`], and gathers their keys and frames until no
/// key waits for one and the frames after have come.
fn paged(app: &mut App, pages: usize) -> Result<Pass, String> {
    let mut pass = Pass::default();
    let mut rng = Lcg(pages as u64);
    for _ in 0..pages {
        app.send_keys("C-v")?;
        thread::sleep(PAGE_PACE + Duration::from_millis(rng.below(16) as u64));
        pass.take(&app.timings()?);
    }
    let started = Instant::now();
    loop {
        let timings = app.timings()?;
        pass.take(&timings);
        if timings["dropped_keys"] != 0 {
            return Err(format!("samples were dropped: {}", timings["dropped_keys"]));
        }
        if timings["keys_waiting"] == 0 {
            break;
        }
        if started.elapsed() > SETTLE_TIMEOUT {
            return Err(format!(
                "{} keys got no frame in {SETTLE_TIMEOUT:?}; is the window hidden?",
                timings["keys_waiting"]
            ));
        }
        thread::sleep(PAGE_PACE);
    }
    if pass.latencies.len() < pages {
        return Err(format!(
            "{} of {pages} pages drew a frame; is the window hidden?",
            pass.latencies.len()
        ));
    }
    Ok(pass)
}

/// The cursor's byte offset.
fn cursor(app: &mut App) -> Result<u64, String> {
    let state = app.call("get-state", None)?;
    (state["cursor"]["offset"].as_u64()).ok_or("no cursor in get-state".to_owned())
}

/// [`LINES`] lines of `text`, each of [`PER_LINE`] characters with a comma every 20, and a full
/// stop at the end.
fn write_cjk(path: &Path, text: Text) -> std::io::Result<()> {
    let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
    let kanji: Vec<char> = KANJI.chars().collect();
    let mut rng = Lcg(5);
    let mut line = String::new();
    for _ in 0..LINES {
        line.clear();
        for k in 0..PER_LINE {
            if k % 20 == 19 {
                line.push('、');
            }
            line.push(match text {
                Text::Japanese => japanese(&mut rng, &kanji),
                Text::Mixed => {
                    let at = 0x4E00 + u32::try_from(rng.below(POOL)).unwrap_or(0);
                    char::from_u32(at).unwrap_or('字')
                }
            });
        }
        line.push('。');
        writeln!(out, "{line}")?;
    }
    out.flush()
}

/// One character of Japanese prose, in the shares [`Text::Japanese`] gives.
fn japanese(rng: &mut Lcg, kanji: &[char]) -> char {
    // Hiragana from ぁ to ん, katakana from ァ to ン: 83 of each.
    let kana = |rng: &mut Lcg, first: u32| char::from_u32(first + rng.below(83) as u32);
    match rng.below(100) {
        0..45 => kana(rng, 0x3041).unwrap_or('の'),
        45..80 => kanji[rng.below(kanji.len())],
        80..92 => kana(rng, 0x30A1).unwrap_or('ア'),
        92..96 => 'ー',
        96..98 => '「',
        _ => '」',
    }
}

#[cfg(test)]
mod tests {
    use super::{KANJI, LINES, PER_LINE, Text, write_cjk};
    use crate::files::TempDir;

    #[test]
    fn the_kanji_are_jis_level_1_each_once() {
        let mut kanji: Vec<char> = KANJI.chars().collect();
        assert_eq!(kanji.len(), 2965);
        assert!(kanji.iter().all(|c| ('\u{4E00}'..='\u{9FFF}').contains(c)));
        kanji.sort_unstable();
        kanji.dedup();
        assert_eq!(kanji.len(), 2965);
    }

    #[test]
    fn each_text_has_its_lines_of_characters_and_japanese_is_mostly_kana_and_kanji() {
        let dir = TempDir::new("cjk-page-test").unwrap();
        for text in [Text::Japanese, Text::Mixed] {
            let path = dir.file("cjk.txt");
            write_cjk(&path, text).unwrap();
            let written = std::fs::read_to_string(&path).unwrap();
            let lines: Vec<&str> = written.lines().collect();
            assert_eq!(lines.len(), LINES, "{text:?}");
            // Three commas, one after each 20 characters, and a full stop.
            assert!(
                lines
                    .iter()
                    .all(|line| line.chars().count() == PER_LINE + 4)
            );
            let kana = |c: &char| ('\u{3041}'..='\u{30FC}').contains(c);
            let share =
                written.chars().filter(kana).count() as f64 / written.chars().count() as f64;
            match text {
                Text::Japanese => assert!((0.5..0.7).contains(&share), "{share}"),
                Text::Mixed => assert!(share < 0.05, "{share}"),
            }
        }
    }
}
