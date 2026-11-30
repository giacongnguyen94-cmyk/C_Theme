import sys, os
import numpy as np
from PIL import Image, ImageFilter
pasta = sys.argv[1]
a = np.array(Image.open(os.path.join(pasta, 'Clock.png')).convert('L')).astype(int)
w = a[76:1612, 112:2160][104:1105]
land = ((w >= 20) & (w < 120)).astype(np.uint8) * 255
im = Image.fromarray(land)
im = im.filter(ImageFilter.MinFilter(3)).filter(ImageFilter.MaxFilter(3))
im = im.filter(ImageFilter.MaxFilter(7)).filter(ImageFilter.MinFilter(7))
W, H = 768, 375
small = np.array(im.resize((W, H), Image.BOX)) > 127
fn = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'src', 'relogio', 'mapa_mundi.inc')
bits = np.packbits(small, axis=1)
with open(fn, 'w', encoding='utf-8') as f:
    f.write('// gerado por tools/mapa-mundi.py: continentes (1 = terra), %d x %d, 1 bit por ponto, da esquerda (bit 7)\n' % (W, H))
    f.write('static const int MAPA_W = %d, MAPA_H = %d;\n' % (W, H))
    f.write('static const double MAPA_LAT_BAIXO = %.3f;  // latitude da última linha\n' % (90 - 180 * (1001 / 1024)))
    f.write('static const unsigned char MAPA_BITS[%d] = {\n' % bits.size)
    flat = bits.ravel()
    for i in range(0, flat.size, 32):
        f.write('    ' + ','.join('0x%02x' % v for v in flat[i:i + 32]) + ',\n')
    f.write('};\n')
Image.fromarray((small * 255).astype(np.uint8)).save(os.path.join(os.environ.get('TEMP', '.'), 'mapa-mundi-teste.png'))
print('gravado', fn, small.mean())
