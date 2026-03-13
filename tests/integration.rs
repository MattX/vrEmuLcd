use vr_emu_lcd::{CharacterRom, PixelState, VrEmuLcd};

/// Port of test/vrEmuLcdTest.c
#[test]
fn hello_world_pixel_output() {
    let mut lcd = VrEmuLcd::new(16, 2, CharacterRom::A00);

    // LCD_CMD_FUNCTION | LCD_CMD_FUNCTION_LCD_2LINE | 0x10  (= 0x38)
    lcd.send_command(0x38);
    // LCD_CMD_CLEAR
    lcd.send_command(0x01);
    // LCD_CMD_HOME
    lcd.send_command(0x02);
    // LCD_CMD_DISPLAY | LCD_CMD_DISPLAY_ON  (= 0x0c)
    lcd.send_command(0x0c);

    // Write "Hello world!" — matching the C test exactly
    for &c in b"Hello" {
        lcd.write_byte(c);
    }
    lcd.write_string(" world!");

    lcd.update_pixels();

    // Build the output string the same way the C test prints it.
    let mut output = String::new();
    for y in 0..lcd.num_pixels_y() {
        for x in 0..lcd.num_pixels_x() {
            output.push(match lcd.pixel_state(x, y) {
                PixelState::Background => ' ',
                PixelState::Off => '.',
                PixelState::On => '#',
            });
        }
        output.push('\n');
    }

    // Print for visual inspection (visible with `cargo test -- --nocapture`)
    print!("{}", output);

    // Basic sanity checks: 'H' column 0 has pixels set at row 0
    // FONT_A00['H'] = [0xfe, 0x10, 0x10, 0x10, 0xfe]; bit 7 of col 0 → row 0 on
    assert_eq!(
        lcd.pixel_state(0, 0),
        PixelState::On,
        "top-left pixel of 'H' should be On"
    );

    // The gutter pixel between char 0 and char 1 is always Background
    assert_eq!(
        lcd.pixel_state(5, 0),
        PixelState::Background,
        "pixel column 5 (1-px gutter) should be Background"
    );

    // The gutter row between row 0 and row 1 is always Background
    let gutter_row = 8; // CHAR_HEIGHT_PX = 8 rows, gutter at y=8
    assert_eq!(
        lcd.pixel_state(0, gutter_row),
        PixelState::Background,
        "gutter row should be Background"
    );
}
