# Tutorial

The following pages describe the

* [installation procedure](./installation.md) to get started with OPOSSUM and
* [first steps](./usage.md) to use the graphical user interface to model and simulate an optical system.

## How OPOSSUM fits together

OPOSSUM consists of three programs built around one library:

* The **core library** holds everything optical: the model, its nodes and the analyzers. The
  programs below only use it.
* The **graphical user interface (GUI)** is where you build and edit a model. When the installed GUI
  starts, it launches the **backend** in the background, a server that holds the model you are
  working on. Every edit travels from the GUI to the backend, and the backend answers with what the
  GUI then shows: the graph, the properties of a node, the 3D view.
* The **command-line tool** `opossum_cli` runs the analyses: it reads a model file (`.opm`), runs the
  analyzers defined in it and writes a report. When you click **Simulate** in the GUI, the GUI hands
  the current model to the command-line tool and shows its output in the simulation window. You can
  also call the command-line tool yourself, for example to analyze a model from a script.

The backend offers a documented REST interface (see [Installation](./installation.md)), so other
programs can use it, too.

Further in-depth documentation can be found at

* the [general concepts](../concepts/concepts.md) section
* the [reference](../reference/reference.md) section for detailed information about specific optical nodes or analyzer modes.

 