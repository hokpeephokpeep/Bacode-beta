# Barcode Studio — Adobe Illustrator CEP Extension Architecture

เอกสารสรุปหลักการออกแบบ **Adobe Illustrator CEP Extension** (ต่อยอดจากแนวทางของ `Script OSD`) เพื่อสร้างระบบ **In-App Barcode / QR Generator** ที่ทำงานร่วมกับตัว Standalone (`bacode-studio.exe`) ได้อย่างลงตัว

---

## 1. โครงสร้าง Extension & การติดตั้ง (CEP 11/12)

```text
extension/
├── CSXS/
│   └── manifest.xml        # <Type>Panel</Type>, --enable-nodejs, --mixed-context, <Icons>, <Geometry>
├── host/
│   └── index.jsx           # ExtendScript API สำหรับอ่าน/สร้าง/แก้ไข/Expand วัตถุบน Artboard
├── js/
│   └── CSInterface.js      # Wrapper สำหรับ evalScript, resizeContent, FlyoutMenu, ThemeColorChanged
├── icons/                  # ไอคอนโมโนโครม 24×24 (Normal, RollOver, DarkNormal, DarkRollOver)
└── index.html              # UI หลัก (Seamless Panel)
```

### หลักการสำคัญของ CEP Panel
- **Seamless Integration:** ดูดสีพื้นหลังจริงของ Illustrator (`appSkinInfo.panelBackgroundColor`) และฟังอีเวนต์ `ThemeColorChanged` เพื่อให้พื้นหลัง Panel กลมกลืนกับโปรแกรม ไม่ซ้อนกรอบ
- **Native Flyout Menu (`≡`):** ย้ายเมนูตั้งค่า/ตัวเลือกเสริมไปไว้ที่ปุ่ม `≡` มุมขวาบนของ Panel ผ่าน `setPanelFlyoutMenu` เพื่อให้พื้นที่ทำงานหลักเหลือเฉพาะส่วนควบคุมที่จำเป็น
- **Auto-Resize & Clearance:**
  - กำหนด `<MinSize>` และ `<MaxSize>` ใน `manifest.xml` เพื่อให้ `csInterface.resizeContent(w, h)` ย่อ-ขยายตามสถานะ UI ได้จริง
  - เว้นระยะขอบล่างเล็กน้อย (`~14px`) เพื่อไม่ให้ Resize Handle มุมขวาล่างของ Illustrator บังปุ่มสำคัญ
- **Auto-Collapse on Unfocus:** พับ Popover/Setting อัตโนมัติเมื่อ `window.blur` (ยกเว้นขณะเปิด Native Color Picker)
- **Typography:** ใช้ `Cascadia Code` สำหรับตัวเลข/รหัส/ASCII และ `Google Sans` (พร้อม fallback ภาษาไทย) สำหรับข้อความ Unicode ไทยผ่าน `@font-face` + `unicode-range`
- **Portable Installer (`.bat`):** มีสคริปต์ `.bat` สำหรับเปิด `PlayerDebugMode = 1` (CSXS 10–13) และสร้าง/ถอด Junction ไปยัง `%APPDATA%\Adobe\CEP\extensions\<ExtensionName>` ใน 1 คลิก
- **Rapid Dev Host:** มี Node.js Dev Server (`dev-host.mjs`) พร้อม Live-Reload เพื่อพัฒนา UI บนเบราว์เซอร์ได้ทันทีโดยไม่ต้องรีสตาร์ท Illustrator ทุกรอบ

---

## 2. แนวคิดการทำงาน: In-App Essential + Standalone Full Power

### A. โหมด In-App (ภายใน Illustrator Panel)
แสดงเฉพาะเครื่องมือที่จำเป็นและใช้บ่อยที่สุดเพื่อความรวดเร็วและไม่เกะกะพื้นที่ทำงาน:
- เลือกประเภท **Barcode / QR** (เช่น `QR Code`, `Code 128`, `EAN-13`, `DataMatrix`)
- ช่องกรอกข้อมูล (`Data / Payload`)
- ปรับขนาด (`Width / Height` หรือ `Scale`), ระยะขอบ (`Quiet Zone`), สี / Overprint
- ปุ่มหลัก: **`Create / Update`** และ **`Expand to Vector`**
- ปุ่ม **`Open Full Studio`** สำหรับเรียกใช้ตัวเต็ม (`bacode-studio.exe`)

### B. การทำงานร่วมกับ Standalone (`bacode-studio.exe`)
- เมื่อกด **`Open Full Studio`** จากใน Extension:
  - ใช้ Node `child_process.spawn` เปิด `bacode-studio.exe`
  - หากมีวัตถุ Barcode/QR ที่เลือกอยู่บน Canvas ให้ส่ง JSON state ปัจจุบันไปพร้อมกัน (ผ่าน CLI args หรือไฟล์ใน **Subfolder** เฉพาะ)
  - เมื่อจัดการเสร็จใน Standalone (เช่น ทำ Batch, ใส่ Template ซับซ้อน, ตั้งค่าขั้นสูง) สามารถส่งผลลัพธ์ (SVG / Vector JSON / Spec) กลับเข้าสู่ Illustrator Panel เพื่อวางหรืออัปเดตลงบน Artboard ได้ทันที

> **กฎการจัดเก็บไฟล์ชั่วคราว (Temp / Hotfolder):**
> ไฟล์ที่จำเป็นต้องเก็บใน Temp หรือ Hotfolder สำหรับการรับ-ส่งข้อมูลระหว่าง Extension กับ Standalone **ต้องเก็บไว้ใน Subfolder เฉพาะเสมอ** (เช่น `%TEMP%\BarcodeStudio\handoff\...` หรือ `%APPDATA%\BarcodeStudio\cache\...`) **ห้ามวางไฟล์ลอยไว้ที่ Root**

---

## 3. โครงสร้างข้อมูล Live Barcode/QR (Non-Destructive จนกว่าจะ Expand)

ใน Illustrator Extension จะไม่มอง Barcode/QR ที่สร้างขึ้นเป็นแค่เส้น Vector ตายตัวตั้งแต่แรก แต่จะมองเป็น **Live Smart Object (Group ที่มี Metadata กำกับ)**

### สถานะที่ 1: Live Data Object (ยังไม่ Expand)
- ตัววัตถุบน Artboard เป็น `GroupItem` ที่บรรจุเส้น Vector ของ Barcode/QR เพื่อการแสดงผลที่คมชัด
- เก็บข้อมูลต้นฉบับไว้ใน `groupItem.note` (หรือ `groupItem.tags`) เป็น JSON:

```json
{
  "app": "barcode-studio",
  "version": 1,
  "symbology": "QR",
  "data": "https://example.com/item/12345",
  "widthMm": 30,
  "heightMm": 30,
  "quietZoneMm": 2,
  "ecLevel": "M",
  "fgColor": "#000000",
  "expanded": false
}
```

- **การแก้ไข / ปรับขนาดแบบ Live:**
  1. เมื่อผู้ใช้คลิกเลือกวัตถุบน Canvas, Host (`index.jsx`) จะตรวจจับ `selection` และอ่าน `item.note`
  2. หากพบ `"app": "barcode-studio"` และ `"expanded": false` → UI ของ Panel จะโหลดค่าเดิม (`symbology`, `data`, `widthMm`, ฯลฯ) ขึ้นมาแสดงให้อัตโนมัติ
  3. เมื่อผู้ใช้แก้ข้อความ เปลี่ยนชนิด Barcode หรือปรับขนาด → สคริปต์จะสร้าง Vector ชุดใหม่แทนที่ไส้ในของ `GroupItem` เดิม ณ ตำแหน่งเดิม (รักษา Layer, ลำดับ Z-order และตำแหน่งอ้างอิงเดิมไว้ครบถ้วน)

### สถานะที่ 2: Expand (`Expand to Vector Path`)
- เมื่อผู้ใช้พอใจแล้วและกดปุ่ม **`Expand`**:
  - ล้าง Metadata (`groupItem.note = ""` / ลบ Tag ของ `barcode-studio`) หรือ Ungroup/รวม Path ตามโครงสร้าง Vector ปกติ
  - ตั้งชื่อ Group / Layer ของชุด Barcode/QR (รวมถึงชุดตัวเลข) ให้มี **Prefix เป็นประเภทของงาน + ตามด้วยข้อมูล (`<symbology> <data>`)** (เช่น `QR https://example.com`, `EAN-13 8850123456789`, `Code 128 ABC-123`) เพื่อให้ง่ายต่อการค้นหาและแยกประเภทใน Layers Panel
  - ตั้งสถานะเป็น **Vector Path ธรรมดาของ Illustrator** อย่างสมบูรณ์
  - หลังจาก Expand แล้ว เมื่อคลิกเลือกวัตถุดังกล่าว Panel จะมองเป็นวัตถุ Vector ทั่วไป (ไม่ถูกดึงกลับมาแก้ไขเป็น Live Barcode/QR อีก)
