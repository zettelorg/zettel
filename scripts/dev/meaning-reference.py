# /// script
# requires-python = "==3.13.*"
# dependencies = [
#   "sentence-transformers==6.3.0",
#   "transformers==5.27.1",
#   "torch==2.16.0",
#   "numpy==2.6.0",
# ]
#
# [[tool.uv.index]]
# name = "pytorch-cpu"
# url = "https://download.pytorch.org/whl/cpu"
# explicit = true
#
# [tool.uv.sources]
# torch = { index = "pytorch-cpu" }
# ///
"""What the official implementation makes of some texts, for the tests of crates/embed.

    mise x uv@0.13.15 -- uv run --script scripts/dev/meaning-reference.py > crates/embed/tests/reference.jsonl

The model is `hotchpotch/bekko-embedding-v1-a25m` at the revision that crates/embed/src/files.rs names, read by
sentence-transformers, which its author names for it. It gets 500 MB from huggingface.co. Run it again when that
revision changes, or to add a text. Each line has a text, the ids of its words and its numbers.

With a file as argument it takes the texts from there instead, a JSON list of strings, to compare many more.
"""

import json
import re
import sys
from pathlib import Path

from sentence_transformers import SentenceTransformer

FILES = (Path(__file__).parents[2] / "crates/embed/src/files.rs").read_text()
# `MOST_WORDS` in crates/embed/src/model.rs.
MOST_WORDS = 512

TEXTS = [
    "calling in sick",
    "What to do when you are ill and cannot work",
    "telecommuting policy",
    "Working from home\nEverybody may work from home on two days of a week. Tell your team the day before.",
    "Watering the plants",
    "  white   space \t at the ends\r\n\r\n\r\nand between  ",
    "Wer krank ist, meldet sich vor neun Uhr bei der Teamleitung.",
    "Der Schlüssel für den Fahrradkeller hängt im Büro. Größe: 3 m².",
    "Où est la clé du local à vélos ? Elle est accrochée dans l’entrée.",
    "¿Cómo pido vacaciones? Rellena el formulario y envíalo a tu jefa.",
    "La riunione è stata spostata a giovedì alle 15:30.",
    "Kto podlewa kwiaty, gdy wszyscy są na urlopie?",
    "Комитет согласился отложить ремонт общественного сада до весны.",
    "Ποιος έχει το κλειδί της αποθήκης;",
    "وافقت اللجنة على تأجيل تجديد الحديقة المجتمعية حتى الربيع.",
    "הוועדה הסכימה לדחות את שיפוץ הגינה הקהילתית עד האביב.",
    "समिति ने सामुदायिक उद्यान के नवीनीकरण को वसंत तक स्थगित करने पर सहमति व्यक्त की।",
    "委員会は、土壌がまだ検査されていないため、共同庭園の改修を春まで延期することに合意しました。",
    "委员会同意将社区花园的翻修推迟到春季，因为土壤尚未经过检测。",
    "위원회는 공동 정원의 개보수를 봄까지 연기하기로 합의했습니다.",
    "คณะกรรมการตกลงเลื่อนการปรับปรุงสวนชุมชนออกไปจนถึงฤดูใบไม้ผลิ",
    "კომიტეტი შეთანხმდა ბაღის განახლების გაზაფხულამდე გადადებაზე.",
    "ኮሚቴው የአትክልት ስፍራ እድሳት እስከ ጸደይ ለማዘግየት ተስማምቷል።",
    "🎉 Party on Friday 👩‍👩‍👧‍👦🏳️‍🌈 bring 🍕 and ☕",
    "𐎀𐎁𐎂 ⠓⠑⠇⠇⠕ \ue000 characters that hardly any model knows \U0001f9ff",
    "fn main() {\n    let x: Vec<u8> = vec![0; 16];\n\treturn x[3] != 0xff;\n}",
    "<table><tr><td>One</td><td>Two</td></tr></table> <h1>Heading</h1> <unused12> [toxicity=0]",
    "192.168.10.1 10.0.0.2 2026-12-31T23:59:59Z 1,234.56 € 9f86d081884c7d659a2feaa0c55ad015",
    "x" * 700,
    "a\u2581b \u2581\u2581 c",
    "The committee agreed to postpone the renovation of the community garden until the spring. " * 60,
]


def constant(name: str) -> str:
    return re.search(rf'const {name}: &str = "(.*)";', FILES)[1]


def main() -> None:
    texts = json.loads(Path(sys.argv[1]).read_text()) if len(sys.argv) > 1 else TEXTS
    model = SentenceTransformer(constant("REPOSITORY"), revision=constant("REVISION"), device="cpu")
    model.max_seq_length = MOST_WORDS
    for text in texts:
        words = model.tokenize([text])["input_ids"][0].tolist()
        numbers = model.encode(text, normalize_embeddings=True).tolist()
        line = {"text": text, "words": words, "numbers": [round(number, 5) for number in numbers]}
        print(json.dumps(line, ensure_ascii=False, separators=(",", ":")))


if __name__ == "__main__":
    main()
