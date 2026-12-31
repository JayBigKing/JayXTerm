#include <CoreText/CoreText.h>

// Some macOS releases provide PingFang through Core Text without standard
// TrueType or CFF outlines. Draw a full-width character into an alpha mask.
bool jayxterm_pingfang(UniChar character, unsigned weight, size_t pixels, uint8_t *mask) {
    CFStringRef name = weight == 600 ? CFSTR("PingFangSC-Semibold")
                     : weight == 500 ? CFSTR("PingFangSC-Medium")
                                     : CFSTR("PingFangSC-Regular");
    CTFontRef font = CTFontCreateWithName(name, pixels, NULL);
    if (!font) {
        return false;
    }

    CFStringRef actual = CTFontCopyPostScriptName(font);
    CGGlyph glyph;
    bool found = actual && CFEqual(actual, name) &&
                 CTFontGetGlyphsForCharacters(font, &character, &glyph, 1);
    if (actual) {
        CFRelease(actual);
    }
    if (!found) {
        CFRelease(font);
        return false;
    }

    CGContextRef context = CGBitmapContextCreate(mask, pixels, pixels, 8, pixels, NULL,
                                                kCGImageAlphaOnly);
    if (!context) {
        CFRelease(font);
        return false;
    }
    // Center the font's line box, preserving the baseline of punctuation.
    CGFloat baseline = (pixels - CTFontGetAscent(font) + CTFontGetDescent(font)) / 2;
    CGPoint origin = CGPointMake(0, baseline);
    CTFontDrawGlyphs(font, &glyph, &origin, 1, context);
    CGContextRelease(context);
    CFRelease(font);
    return true;
}
