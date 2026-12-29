# Case

For the Waveshare ESP32-S3-ePaper-1.54 **V2 without touch**, in the height and width of the stock case. Not printed yet.

| File | What |
|---|---|
| `stl/test.stl` | Thin ring. **Print this first** |
| `stl/front.stl` | Front and sides |
| `stl/back.stl` | Back plate with the battery holder, for a battery of 25 x 35 x 5 mm. **Set your own battery size first** |
| `case.scad` | The design ([OpenSCAD](https://openscad.org)); sizes to change are at the top |

**Printing** (Bambu Lab A1, 0.4 nozzle): PETG, 0.20 mm layers, 4 walls, **supports off**. Leave the parts the way they load.
PLA works for the test ring, but the button tongues may break sooner.

**After printing:** under the loose end of each button is a tiny peg. Cut it with a knife, then the button can move.

**Check on the test ring**
1. The four holes line up with the board
2. Both buttons click and spring back (the one with the dot is BOOT, which records)
3. The USB cable and the memory card go in
4. The small hole beside the USB port is where the stock case has its microphone hole

**Putting it together:** switch the recorder off and unplug the USB cable first. Unplug the speaker; it has no place here. Four M2 x 10 mm screws
for plastic. Do not press on the battery or pull its wires, and keep the battery away from sharp solder joints with a piece of tape.
