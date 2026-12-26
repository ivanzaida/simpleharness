using System.Drawing;
using System.Windows.Forms;

// The person works on this computer meanwhile.
class Quiet : Form {
  protected override bool ShowWithoutActivation { get { return true; } }
  protected override CreateParams CreateParams {
    get { var made = base.CreateParams; made.ExStyle |= 0x08000080; return made; }
  }

  static void Main() {
    // It ends by itself if the test does not come to that.
    var ends = new Timer { Interval = 60000, Enabled = true };
    ends.Tick += (_, e) => Application.Exit();
    Application.Run(new Quiet {
      StartPosition = FormStartPosition.Manual, Location = new Point(-9000, -9000), ShowInTaskbar = false, Text = "TITLE",
    });
  }
}
