use std::time::{SystemTime, UNIX_EPOCH};

use crate::font::{FONT_A00, FONT_A02, FONT_GFX};

// ── private constants ────────────────────────────────────────────────────────

const CHAR_WIDTH_PX: usize = 5;
const CHAR_HEIGHT_PX: usize = 8;
const GFX_CHAR_WIDTH_PX: usize = 8;
const GFX_CHAR_HEIGHT_PX: usize = 16;

const DATA_WIDTH_CHARS_1ROW: usize = 80;
const DATA_WIDTH_CHARS_2ROW: usize = 40;
const DATA_WIDTH_CHARS_4ROW: usize = 20;
const DATA_WIDTH_CHARS_GFX: usize = 16;
const DDRAM_SIZE: usize = 128;
const DDRAM_VISIBLE_SIZE: usize = 80;

const GRAPHICS_WIDTH_PX: usize = 128;
const GRAPHICS_HEIGHT_PX: usize = 64;
const GDRAM_SIZE: usize = GRAPHICS_WIDTH_PX * GRAPHICS_HEIGHT_PX / 8;

const CGRAM_STORAGE_CHARS: usize = 16;
const DEFAULT_CGRAM_BYTE: u8 = 0xaa;

const CURSOR_BLINK_PERIOD_MS: u128 = 350;
const CURSOR_BLINK_CYCLE_MS: u128 = 700;

// HD44780 command bit constants (mirror vrEmuLcd.h)
const LCD_CMD_CLEAR: u8 = 0x01;
const LCD_CMD_HOME: u8 = 0x02;
const LCD_CMD_ENTRY_MODE: u8 = 0x04;
const LCD_CMD_ENTRY_MODE_INCREMENT: u8 = 0x02;
const LCD_CMD_ENTRY_MODE_SHIFT: u8 = 0x01;
const LCD_CMD_DISPLAY: u8 = 0x08;
const LCD_CMD_DISPLAY_ON: u8 = 0x04;
const LCD_CMD_DISPLAY_CURSOR: u8 = 0x02;
const LCD_CMD_DISPLAY_CURSOR_BLINK: u8 = 0x01;
const LCD_CMD_SHIFT: u8 = 0x10;
const LCD_CMD_SHIFT_DISPLAY: u8 = 0x08;
const LCD_CMD_SHIFT_RIGHT: u8 = 0x04;
const LCD_CMD_FUNCTION: u8 = 0x20;
const LCD_CMD_FUNCTION_EXT_MODE: u8 = 0x04;
const LCD_CMD_EXT_FUNCTION_GFX: u8 = 0x02;
const LCD_CMD_SET_CGRAM_ADDR: u8 = 0x40;
const LCD_CMD_SET_DRAM_ADDR: u8 = 0x80;

const CURSOR_MASK: u8 = LCD_CMD_DISPLAY_CURSOR_BLINK | LCD_CMD_DISPLAY_CURSOR;

// Row offsets for multi-row text LCD and graphics-text LCD
static ROW_OFFSETS: [usize; 4] = [0x00, 0x40, 0x14, 0x54];
static ROW_OFFSETS_GFX: [usize; 4] = [0x00, 0x10, 0x08, 0x18];

// ── public types ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharacterRom {
    A00,
    A02,
}

/// Pixel state returned by `pixel_state()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i8)]
pub enum PixelState {
    /// No pixel — character border gap
    Background = -1,
    /// Pixel off
    Off = 0,
    /// Pixel on
    On = 1,
}

// ── main struct ──────────────────────────────────────────────────────────────

pub struct VrEmuLcd {
    cols: usize,
    rows: usize,
    entry_mode_flags: u8,
    display_flags: u8,
    scroll_offset: i32,

    dd_ram: Box<[u8]>,
    /// Current byte index into dd_ram (replaces ddPtr)
    dd_idx: usize,
    data_width_cols: usize,

    /// column-major: cg_ram[char_idx][col] encodes 8 rows as bits (MSB = row 0)
    cg_ram: [[u8; 8]; 16],
    /// Flat byte offset into cg_ram (replaces cgPtr)
    cg_idx: usize,
    /// True when CGRAM address has been set (cgPtr != NULL in C)
    cg_active: bool,

    gd_ram: Option<Box<[u8]>>,
    gd_idx: usize,
    extended_mode: bool,
    graphics_mode: bool,
    /// None = 0xff sentinel (two-step address for graphics mode)
    graphics_v_addr: Option<u8>,

    character_rom: CharacterRom,

    /// 255u8 encodes background (-1i8); 0 = off; 1 = on
    pixels: Box<[u8]>,
    pixels_width: usize,
    pixels_height: usize,
}

// ── implementation ───────────────────────────────────────────────────────────

impl VrEmuLcd {
    pub fn new(cols: usize, rows: usize, rom: CharacterRom) -> Self {
        let mut cols = cols;
        let mut rows = rows;
        let mut is_graphics = false;

        if cols == GRAPHICS_WIDTH_PX && rows == GRAPHICS_HEIGHT_PX {
            cols = 16;
            rows = 4;
            is_graphics = true;
        }

        let cols = cols.clamp(8, 40);
        let rows = {
            let r = rows.clamp(1, 4);
            if r == 3 { 2 } else { r }
        };

        let data_width_cols = if is_graphics {
            DATA_WIDTH_CHARS_GFX
        } else {
            match rows {
                1 => DATA_WIDTH_CHARS_1ROW,
                2 => DATA_WIDTH_CHARS_2ROW,
                _ => DATA_WIDTH_CHARS_4ROW, // 4
            }
        };

        let (pixels_width, pixels_height, gd_ram) = if is_graphics {
            (
                GRAPHICS_WIDTH_PX,
                GRAPHICS_HEIGHT_PX,
                Some(vec![0u8; GDRAM_SIZE].into_boxed_slice()),
            )
        } else {
            (
                cols * (CHAR_WIDTH_PX + 1) - 1,
                rows * (CHAR_HEIGHT_PX + 1) - 1,
                None,
            )
        };

        let num_pixels = pixels_width * pixels_height;

        let mut lcd = VrEmuLcd {
            cols,
            rows,
            entry_mode_flags: LCD_CMD_ENTRY_MODE_INCREMENT,
            display_flags: 0,
            scroll_offset: 0,
            dd_ram: vec![b' '; DDRAM_SIZE].into_boxed_slice(),
            dd_idx: 0,
            data_width_cols,
            cg_ram: [[DEFAULT_CGRAM_BYTE; 8]; 16],
            cg_idx: 0,
            cg_active: false,
            gd_ram,
            gd_idx: 0,
            extended_mode: false,
            graphics_mode: false,
            graphics_v_addr: None,
            character_rom: rom,
            pixels: vec![255u8; num_pixels].into_boxed_slice(),
            pixels_width,
            pixels_height,
        };

        lcd.update_pixels();
        lcd
    }

    // ── address helpers ───────────────────────────────────────────────────────

    /// Advance dd_idx, wrapping correctly for the display configuration.
    fn increment(&mut self) {
        self.dd_idx = self.dd_idx.wrapping_add(1);
        let offset = self.dd_idx;

        if self.gd_ram.is_some() {
            if offset >= 0x40 {
                self.dd_idx = 0;
            }
        } else if self.rows > 1 {
            if offset == 0x28 {
                self.dd_idx = 0x40;
            } else if offset == 0x68 || offset >= DDRAM_SIZE {
                self.dd_idx = 0;
            }
        } else if offset >= DDRAM_VISIBLE_SIZE {
            self.dd_idx = 0;
        }
    }

    /// Retreat dd_idx, wrapping correctly for the display configuration.
    fn decrement(&mut self) {
        self.dd_idx = self.dd_idx.wrapping_sub(1);
        let offset = self.dd_idx; // could be usize::MAX if was 0

        if self.gd_ram.is_some() {
            if offset == usize::MAX {
                self.dd_idx = 0x3f;
            }
        } else if self.rows > 1 {
            if offset == usize::MAX {
                self.dd_idx = 0x67;
            } else if offset == 0x39 {
                self.dd_idx = 0x27;
            }
        }

        // Second check mirrors the C: `if (offset == -1) ddPtr += DDRAM_VISIBLE_SIZE`
        if offset == usize::MAX {
            self.dd_idx = self.dd_idx.wrapping_add(DDRAM_VISIBLE_SIZE) % DDRAM_SIZE;
        } else if offset >= DDRAM_SIZE {
            self.dd_idx = 0;
        }
    }

    /// Advance the active pointer after a read or write — mirrors C doShift().
    fn do_shift(&mut self) {
        if self.cg_active {
            if self.entry_mode_flags & LCD_CMD_ENTRY_MODE_INCREMENT != 0 {
                self.cg_idx = (self.cg_idx + 1) % 128;
            } else {
                self.cg_idx = if self.cg_idx == 0 { 127 } else { self.cg_idx - 1 };
            }
        } else if self.graphics_mode {
            self.gd_idx = (self.gd_idx + 1) % GDRAM_SIZE;
        } else {
            if self.entry_mode_flags & LCD_CMD_ENTRY_MODE_SHIFT != 0 {
                if self.entry_mode_flags & LCD_CMD_ENTRY_MODE_INCREMENT != 0 {
                    self.scroll_offset += 1;
                } else {
                    self.scroll_offset -= 1;
                }
            }
            if self.entry_mode_flags & LCD_CMD_ENTRY_MODE_INCREMENT != 0 {
                self.increment();
            } else {
                self.decrement();
            }
        }
    }

    /// Normalise scroll_offset to ≥ 0. Must be called before compute_data_offset.
    fn normalise_scroll(&mut self) {
        while self.scroll_offset < 0 {
            self.scroll_offset += self.data_width_cols as i32;
        }
    }

    /// Compute the ddRam index for display position (row, col).
    /// Assumes scroll_offset ≥ 0 (call normalise_scroll first).
    fn compute_data_offset(&self, row: usize, col: usize) -> usize {
        let row = row.min(self.rows - 1);
        let data_col =
            (col + self.scroll_offset as usize) % self.data_width_cols;

        let row_offset = if self.rows > 1 {
            if self.gd_ram.is_some() {
                ROW_OFFSETS_GFX[row] * 2
            } else {
                ROW_OFFSETS[row]
            }
        } else {
            row * self.data_width_cols
        };

        row_offset + data_col
    }

    // ── public API ────────────────────────────────────────────────────────────

    /// Send a command byte (RS=low).
    pub fn send_command(&mut self, command: u8) {
        if command & LCD_CMD_SET_DRAM_ADDR != 0 {
            let offset = (command & 0x7f) as usize;
            if self.graphics_mode {
                if self.graphics_v_addr.is_none() {
                    self.graphics_v_addr = Some((offset & 0x1f) as u8);
                } else {
                    let h_addr = offset & 0x0f;
                    self.gd_idx =
                        self.graphics_v_addr.unwrap() as usize * 32 + h_addr * 2;
                    self.graphics_v_addr = None;
                }
            } else if self.gd_ram.is_some() {
                self.dd_idx = (offset & 0x3f) * 2;
            } else {
                self.dd_idx = offset;
            }
            self.cg_active = false;
        } else if command & LCD_CMD_SET_CGRAM_ADDR != 0 {
            self.cg_idx = (command & 0x3f) as usize;
            self.cg_active = true;
        } else if command & LCD_CMD_FUNCTION != 0 {
            if self.gd_ram.is_some() {
                self.extended_mode = command & LCD_CMD_FUNCTION_EXT_MODE != 0;
                if self.extended_mode {
                    self.graphics_mode = command & LCD_CMD_EXT_FUNCTION_GFX != 0;
                }
            }
        } else if command & LCD_CMD_SHIFT != 0 {
            if command & LCD_CMD_SHIFT_DISPLAY != 0 {
                if command & LCD_CMD_SHIFT_RIGHT != 0 {
                    self.scroll_offset -= 1;
                } else {
                    self.scroll_offset += 1;
                }
            } else if command & LCD_CMD_SHIFT_RIGHT != 0 {
                self.increment();
            } else {
                self.decrement();
            }
        } else if command & LCD_CMD_DISPLAY != 0 {
            self.display_flags = command;
        } else if command & LCD_CMD_ENTRY_MODE != 0 {
            self.entry_mode_flags = command;
        } else if command & LCD_CMD_HOME != 0 {
            self.dd_idx = 0;
            self.scroll_offset = 0;
        } else if command & LCD_CMD_CLEAR != 0 {
            self.dd_ram.fill(b' ');
            self.dd_idx = 0;
            self.scroll_offset = 0;
        }
    }

    /// Write a data byte (RS=high, R/W=low).
    pub fn write_byte(&mut self, data: u8) {
        if self.cg_active {
            let row = self.cg_idx % CHAR_HEIGHT_PX;
            let char_i = self.cg_idx / CHAR_HEIGHT_PX;
            for col in 0..CHAR_WIDTH_PX {
                let bit = data & (0x10u8 >> col); // (1 << (CHAR_WIDTH_PX-1)) >> col
                if bit != 0 {
                    self.cg_ram[char_i][col] |= 0x80u8 >> row;
                } else {
                    self.cg_ram[char_i][col] &= !(0x80u8 >> row);
                }
            }
        } else if self.graphics_mode {
            if let Some(ref mut gd) = self.gd_ram {
                gd[self.gd_idx] = data;
            }
        } else {
            self.dd_ram[self.dd_idx] = data;
        }
        self.do_shift();
    }

    /// Read a data byte and advance the address (RS=high, R/W=high).
    pub fn read_byte(&mut self) -> u8 {
        let data = self.read_byte_no_inc();
        self.do_shift();
        data
    }

    /// Read a data byte without advancing the address.
    pub fn read_byte_no_inc(&self) -> u8 {
        if self.cg_active {
            let row = self.cg_idx % CHAR_HEIGHT_PX;
            let char_i = self.cg_idx / CHAR_HEIGHT_PX;
            let mut data = 0u8;
            for col in 0..CHAR_WIDTH_PX {
                if self.cg_ram[char_i][col] & (0x80u8 >> row) != 0 {
                    data |= 0x10u8 >> col;
                }
            }
            data
        } else {
            self.dd_ram[self.dd_idx]
        }
    }

    /// Read the current address counter (RS=low, R/W=high).
    pub fn read_address(&self) -> u8 {
        if self.cg_active {
            (self.cg_idx & 0x3f) as u8
        } else {
            let addr = (self.dd_idx & 0x7f) as u8;
            if self.gd_ram.is_some() { addr >> 1 } else { addr }
        }
    }

    /// Write each byte of `s` via write_byte.
    pub fn write_string(&mut self, s: &str) {
        for &b in s.as_bytes() {
            self.write_byte(b);
        }
    }

    /// Return the ddRam offset for display position (row, col), normalising
    /// scroll_offset if needed.
    pub fn get_data_offset(&mut self, row: usize, col: usize) -> usize {
        self.normalise_scroll();
        self.compute_data_offset(row, col)
    }

    /// Return the column-encoded pixel data for character `c`.
    ///
    /// - c 0–15  → CGRAM
    /// - c 16–255 → ROM font
    pub fn char_bits(&self, c: u8) -> &[u8] {
        if self.gd_ram.is_some() {
            // graphics LCD uses the GFX font; CGRAM chars fall back to index 16
            let idx = if (c as usize) < CGRAM_STORAGE_CHARS {
                0
            } else {
                c as usize - CGRAM_STORAGE_CHARS
            };
            &FONT_GFX[idx]
        } else if (c as usize) < CGRAM_STORAGE_CHARS {
            &self.cg_ram[c as usize]
        } else {
            let idx = c as usize - CGRAM_STORAGE_CHARS;
            match self.character_rom {
                CharacterRom::A00 => &FONT_A00[idx],
                CharacterRom::A02 => &FONT_A02[idx],
            }
        }
    }

    /// Regenerate the pixel buffer from current RAM contents.
    pub fn update_pixels(&mut self) {
        self.normalise_scroll();

        // ── graphics-pixel mode ───────────────────────────────────────────────
        if self.gd_ram.is_some() && self.graphics_mode {
            let gd_ram = self.gd_ram.as_ref().unwrap();
            let pw = self.pixels_width;
            for y_pos in 0..GRAPHICS_HEIGHT_PX {
                let offset = (y_pos & 0x1f) * 32 + if y_pos & 0x20 != 0 { 16 } else { 0 };
                for x_pos in 0..(GRAPHICS_WIDTH_PX / 8) {
                    let b = gd_ram[offset + x_pos];
                    for i in 0..8usize {
                        self.pixels[y_pos * pw + x_pos * 8 + i] =
                            if b & (0x80u8 >> i) != 0 { 1 } else { 0 };
                    }
                }
            }
            return;
        }

        // ── cursor blink ──────────────────────────────────────────────────────
        let mut cursor_on = self.display_flags & CURSOR_MASK;
        if self.display_flags & LCD_CMD_DISPLAY_CURSOR_BLINK != 0
            && !cursor_blink_on()
        {
            cursor_on &= !LCD_CMD_DISPLAY_CURSOR_BLINK;
        }
        let display_on = self.display_flags & LCD_CMD_DISPLAY_ON != 0;

        let is_gfx_text = self.gd_ram.is_some(); // gdRam exists but not graphicsMode
        let char_w = if is_gfx_text { GFX_CHAR_WIDTH_PX } else { CHAR_WIDTH_PX };
        let char_h = if is_gfx_text { GFX_CHAR_HEIGHT_PX } else { CHAR_HEIGHT_PX };
        let cell_w = if is_gfx_text { char_w } else { char_w + 1 };
        let cell_h = if is_gfx_text { char_h } else { char_h + 1 };
        let pw = self.pixels_width;

        for row in 0..self.rows {
            for col in 0..self.cols {
                let char_top_left = row * cell_h * pw + col * cell_w;
                let dd_offset = self.compute_data_offset(row, col);
                let char_code = self.dd_ram[dd_offset];
                let draw_cursor = cursor_on != 0 && self.dd_idx == dd_offset;

                // Copy char bits to a local array to avoid borrow conflicts
                // when we later mutate self.pixels.
                let bits: [u8; 16] = {
                    let b = self.char_bits(char_code);
                    let mut arr = [0u8; 16];
                    let len = b.len().min(16);
                    arr[..len].copy_from_slice(&b[..len]);
                    arr
                };

                for y in 0..char_h {
                    let mut px = char_top_left + y * pw;
                    for x in 0..char_w {
                        if !display_on {
                            self.pixels[px] = 255;
                            // intentionally no px increment — mirrors C behaviour
                            continue;
                        }

                        self.pixels[px] = if is_gfx_text {
                            // GFX font: row-major (bits[y] & (0x80 >> x))
                            if bits[y] & (0x80u8 >> x) != 0 { 1 } else { 0 }
                        } else {
                            // text font: column-major (bits[x] & (0x80 >> y))
                            if bits[x] & (0x80u8 >> y) != 0 { 1 } else { 0 }
                        };

                        if draw_cursor
                            && ((cursor_on & LCD_CMD_DISPLAY_CURSOR_BLINK != 0)
                                || (cursor_on & LCD_CMD_DISPLAY_CURSOR != 0
                                    && y == char_h - 1))
                        {
                            self.pixels[px] = 1;
                        }

                        px += 1;
                    }
                }
            }
        }
    }

    pub fn num_pixels_x(&self) -> usize {
        self.pixels_width
    }

    pub fn num_pixels_y(&self) -> usize {
        self.pixels_height
    }

    /// Pixel state at (x, y). Returns Background for out-of-bounds.
    pub fn pixel_state(&self, x: usize, y: usize) -> PixelState {
        let offset = y * self.pixels_width + x;
        if offset < self.pixels.len() {
            match self.pixels[offset] {
                0 => PixelState::Off,
                1 => PixelState::On,
                _ => PixelState::Background,
            }
        } else {
            PixelState::Background
        }
    }

    /// Raw pixel slice (255 = background, 0 = off, 1 = on).
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
}

// ── helpers ───────────────────────────────────────────────────────────────────

fn cursor_blink_on() -> bool {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    (ms % CURSOR_BLINK_CYCLE_MS) < CURSOR_BLINK_PERIOD_MS
}
