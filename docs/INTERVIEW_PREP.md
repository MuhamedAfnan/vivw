# Interview Preparation — STMicroelectronics IMU Validation Platform Internship

Primary language: English. French B1 versions at the end.
Rule: never claim real STM32, Rust-in-production, PySide6-in-production or PCB experience.
Say what you built, what it simulates, and what you would learn next.

---

## A. Project explanation (60–90 seconds)

> "To prepare for this internship I built a software-in-the-loop version of an IMU validation
> platform, with the same three-layer architecture as in the job description: a PySide6 GUI,
> a PC daemon in Rust, and — instead of an STM32 and a daughterboard — a simulation backend.
>
> The GUI talks to the Rust daemon over local TCP with a JSON Lines protocol. The daemon
> serves several clients at once, one thread per client sharing state behind a mutex, and it
> reaches the device only through a Rust trait, a hardware abstraction layer, so the
> simulator could be replaced by a real STM32 backend without changing the commands.
>
> The simulated IMU has a register map, ODR and full-scale settings, bias, noise and
> saturation. I simulated SPI and I²C at transaction level with a communication log, plus
> fault injection — for example, a missing sensor gives a NACK on I²C but silently reads
> 0xFF on SPI. There's also a virtual daughterboard with ADC, DAC and GPIO for signal
> monitoring and forcing, with loopbacks, and an automated suite of 14 tests that produces
> PASS/FAIL reports.
>
> Everything is simulated, so it proves the software architecture and test logic, not
> electrical performance — but it helped me understand what each layer of your platform
> has to do."

---

## B. Demonstration script (2–3 minutes)

Before: run `.\start_vivw.ps1`, maximize the window.

| Time | Action | What to say |
|---|---|---|
| 0:00 | IMU tab: Profile SIM-IMU-A, Bus SPI, **Connect** | "Connecting first reads WHO_AM_I. In the log: chip select low, MOSI sends 0x80 — register 0 with the read bit — MISO returns 0xA1, then two register writes configure 104 Hz and ±2 g." |
| 0:30 | **Start live data** | "Z is about 1 g — gravity — X and Y near zero. The gyro isn't rotating but each axis sits at an offset: that's bias, which validation measures at rest." |
| 0:55 | Stop. Analog/Digital I/O tab: **HIGH** on GPIO4 | "Digital forcing: GPIO4 goes high and GPIO3, its loopback, follows. Every transition is timestamped." |
| 1:15 | Force DC **2.0 V** on AOUT0 | "Analog forcing: the DAC gets code ~2482 and AIN3, the loopback ADC input, measures 2.0 V. AIN0 shows quantization: 1.2 V is code 1489." |
| 1:40 | Validation tab, fault None, **Run all tests** | "Fourteen deterministic tests, each with objective, expected and actual. 13 pass; FIFO is skipped because I didn't model it — I prefer an honest skip to a fake pass." |
| 2:05 | Fault **Bit flip**, **Run all tests** | "Now one bit is corrupted. Device connection still passes — the bus saw no error — but identification reads 0xA5 instead of 0xA1, register read-back and plausibility fail. A bus without errors doesn't mean the data is right." |
| 2:35 | **Export CSV** | "The report is exported with configuration and timestamp for traceability." |

---

## C. Technical questions and answers

### MEMS sensors
1. **How does a MEMS accelerometer work?** A proof mass on springs moves under acceleration; the displacement changes a capacitance, which an ASIC converts to a digital value.
2. **Why does a still accelerometer read 1 g?** It measures specific force; at rest the support pushes up against gravity, so the axis aligned with gravity reads about 1 g.
3. **How does a MEMS gyroscope work?** A vibrating mass experiences a Coriolis force when rotated; the force is proportional to angular rate and is sensed capacitively.
4. **What is bias / zero-rate level?** The output with no input. It varies between parts and with temperature; it's measured at rest and often calibrated out.
5. **Full scale vs sensitivity?** Full scale is the range (±2 g). Sensitivity is the value of one LSB; larger range means coarser resolution.
6. **What is ODR?** Output data rate — how many new samples per second.
7. **What is noise density?** Noise per square root of bandwidth; total noise grows with bandwidth, so ODR and filters affect it.
8. **Why a FIFO?** The sensor buffers samples so the host can read them in bursts, reducing interrupts and power and avoiding lost samples.
9. **What is saturation and how do you detect it?** Inputs beyond full scale clip at the maximum code (±32767); detect values pinned at the limits.

### SPI
10. **Describe SPI.** Four wires: SCLK, MOSI, MISO, CS. Synchronous, full duplex, master-driven clock, device selected by pulling its CS low.
11. **What are CPOL and CPHA?** CPOL is the idle clock level; CPHA chooses which edge samples data. Together they give modes 0–3; both sides must match.
12. **How do you read a register over SPI?** CS low, send address with the read bit, send a dummy byte while the sensor shifts the value out on MISO, CS high.
13. **SPI reads 0xFF everywhere — causes?** MISO floating or pulled up, sensor unpowered, wrong CS, sensor in a different interface mode. Check with a logic analyser.
14. **Can SPI detect a missing device?** No — there is no acknowledge. Check WHO_AM_I.

### I²C
15. **Describe I²C.** Two open-drain lines, SDA and SCL, with pull-ups; 7-bit addresses; START/STOP conditions; ACK/NACK after each byte.
16. **Why pull-up resistors?** Devices only pull low; the resistor returns the line high. The value balances rise time against current.
17. **What does a NACK on the address byte mean?** No device at that address responded: wrong address, unpowered, missing or broken wiring.
18. **Repeated START?** Changing from write (register address) to read without releasing the bus.

### I3C
19. **What does I3C improve over I²C?** Higher speed with push-pull signalling, dynamic address assignment, in-band interrupts, while keeping two wires and compatibility with many I²C devices.
20. **Why might ST's platform need it?** Newer MEMS sensors support I3C; validating them needs the platform to speak it.

### STM32 and embedded C
21. **HAL vs LL?** HAL is portable and higher-level; LL is thin register access, faster and more controllable.
22. **What does CubeMX do?** Configures pins, clocks and peripherals and generates initialization code.
23. **What is DMA and why use it here?** Hardware that moves data (ADC, SPI) to memory without the CPU, enabling high sample rates.
24. **How would you read IMU data efficiently?** Data-ready interrupt → DMA SPI burst read → ring buffer → host link.
25. **What belongs in an ISR?** Minimal work: clear the flag, store or signal; process outside the ISR.
26. **Why `volatile` in C?** It tells the compiler a variable can change outside normal flow (ISR, hardware register), so it must not optimise reads away.

### Rust
27. **Why Rust for the daemon?** Native speed, no garbage collector pauses, errors handled explicitly with `Result`, data races prevented at compile time — good for a long-running, multi-client hardware service.
28. **Ownership and borrowing?** Each value has one owner; others borrow it, either many read-only borrows or one mutable borrow. Example: `BufReader::new(stream)` moves the socket, so I cloned it first for writing.
29. **`Option` vs `Result`?** `Option` = value may be absent (no device connected); `Result` = operation may fail with an error. The `?` operator propagates errors.
30. **What is a trait?** An interface. My `Transport` trait lets a real STM32 backend replace the simulator.
31. **How did you share state between threads?** `Arc<Mutex<DaemonState>>`: Arc for shared ownership, Mutex for exclusive access; the trait requires `Send`.

### PySide6
32. **Signals and slots?** Signals are events, slots are callables; `connect` links them. Across threads, Qt queues the call to the receiver's thread.
33. **Why did the GUI freeze, and how did you fix it?** A blocking network call ran in the event loop. I moved it to a QThread worker that communicates only through signals.

### ADC, DAC, GPIO, timers
34. **ADC resolution and LSB?** N bits → 2ᴺ codes; LSB = Vref/(2ᴺ−1); 12-bit at 3.3 V ≈ 0.8 mV.
35. **Why might you need an external DAC?** The MCU may have no DAC, too few channels, too low resolution or the wrong output range.
36. **Monitoring vs forcing?** Monitoring measures a signal; forcing imposes one to create a known test condition.
37. **Push-pull vs open-drain?** Push-pull drives high and low; open-drain only pulls low and needs a pull-up (used for shared lines like I²C).
38. **How to generate a precise pulse?** A hardware timer in PWM or output-compare mode, not a software delay loop.

### Instruments, daughterboard, validation
39. **Oscilloscope vs logic analyser?** Scope shows analog shape: levels, ringing, rise times, noise. Logic analyser captures many digital channels and decodes SPI/I²C.
40. **Why a custom daughterboard per IMU?** Different packages, pinouts, supply and I/O voltages, interfaces and interrupt pins; the board adapts each IMU to a common STM32 base and adds conditioning, level shifting, test points and protection.
41. **How do you know your test bench itself is correct?** Loopbacks and known references: force a value, measure it back; validate with instruments before testing devices.
42. **What makes a good validation test?** Clear objective, expected value with tolerance, deterministic setup, actual value recorded, PASS/FAIL, and proof that it can fail (fault injection).
43. **The bus reports no error but data is wrong — how do you catch it?** Content checks: WHO_AM_I, write/read-back, plausibility limits, CRC where available.

---

## D. Connecting to my experience (honest versions)

- **LAAS-CNRS internship:** "I worked on a Raspberry Pi mobile robot: sensor acquisition, Python validation scripts and a STOP override state machine. That's where I learned to separate control logic from the rest and to verify sensor data systematically — the same ideas as the daemon/GUI split and the validation engine here."
- **ESP32 + GY-271:** "I integrated an I²C magnetometer on ESP32 — reading registers, checking the ID, converting raw values. In VIVW the host link and device link are the same two levels I had there: ESP32 to PC over USB-serial, ESP32 to sensor over I²C."
- **Python sensor validation:** "My validation scripts checked ranges and consistency; VIVW formalises that with expected/actual, tolerances, PASS/FAIL and reports."
- **Oscilloscope:** "I've used an oscilloscope in the lab; on a real version of this bench I would check SPI/I²C signal quality with it, and decode transactions with a logic analyser."
- **FPGA / Zynq / VHDL:** "VHDL taught me to think in clock edges and synchronous logic — useful for understanding SPI modes and timing. Zynq gave me exposure to hardware/software partitioning, similar to splitting work between STM32 firmware and the PC daemon."

---

## E. Handling weak points

- **"Have you used STM32?"** "Not on real hardware yet. I've worked with ESP32 and Raspberry Pi and the same peripherals — GPIO, I²C, SPI, UART, ADC, interrupts. I've studied what STM32 firmware for this platform would need — CubeMX, HAL/LL, DMA, timers — and designed my daemon's Transport trait so a real STM32 backend could plug in. I expect to be productive quickly with a board in hand."
- **"Have you programmed in Rust?"** "Not professionally. I learned it for this project and wrote the daemon myself: TCP server, serde, traits, error handling with Result, and multi-client threads with Arc and Mutex, with 36 unit tests. I can explain ownership and borrowing with examples from my own code."
- **"Have you developed PySide6 applications?"** "This project is my first. It has three tabs, live plots, a QThread worker — I deliberately reproduced a frozen GUI first, then fixed it — and CSV/JSON export."
- **"Have you designed a daughterboard?"** "No. I understand what it must provide — supply and level shifting matched to the IMU, conditioning, protection on forced lines, test points, connectors — and I'd want to learn ST's PCB flow and design rules with the team."
- **"How comfortable are you with SPI?"** "Comfortable with the protocol — modes, read bit, burst reads, debugging symptoms like 0xFF reads. My practical hands-on experience is stronger on I²C; I'd like to verify SPI timing on real hardware with a logic analyser."
- **"How would you learn a new sensor family?"** "Datasheet first: interfaces, register map, WHO_AM_I, configuration and output registers, timing. Then the application notes. Then bring-up: read the ID, configure, read data, compare with expected values, and only then automate the tests."

---

## F. Questions to ask the interviewers

1. Which IMU variants does the platform target, and which interfaces — SPI, I²C, I3C?
2. What is the host link between the PC and the STM32 today, and which STM32 family is used?
3. What instruments are on the bench — oscilloscopes, logic analysers, source-measure units?
4. Which analog and digital signals need monitoring or forcing — supplies, interrupt pins, mode pins?
5. For the daughterboards, would I do schematic and layout, or work with a hardware team? Which tools?
6. How is my time likely to be split between Rust, firmware and GUI work?
7. Does the daemon already exist, and how is it tested — any simulation or hardware-in-the-loop?

---

## G. Learning-review questions (from the build)

1. Why does the GUI talk to a separate daemon instead of calling the hardware directly?
2. What problem does the newline in JSON Lines solve?
3. Which link uses SPI/I²C, and why can't you say "the platform uses USB"?
4. Why did we need `try_clone()` on the TCP stream?
5. What does the `?` operator do?
6. Why did the GUI freeze, and why does a QThread worker fix it?
7. Why does SPI read 0xFF when the sensor is missing, while I²C gives a NACK?
8. Why did "Device connection" pass with the bit-flip fault?
9. What is a loopback, and why does a test bench need one?

---

## H. Versions françaises (niveau B1)

**Présentation du projet**
> « Pour préparer ce stage, j'ai construit une simulation d'une plateforme de validation
> d'IMU MEMS. Il y a trois parties, comme dans l'offre : une interface PySide6, un démon PC
> en Rust, et une simulation qui remplace la carte STM32 et la carte fille. L'interface
> communique avec le démon en TCP avec des messages JSON. Le démon accède au capteur par
> une interface abstraite, donc on pourrait remplacer la simulation par un vrai STM32.
> J'ai simulé les protocoles SPI et I²C, l'injection de défauts, la surveillance et le
> forçage de signaux analogiques et numériques, et 14 tests automatiques avec un rapport
> PASS/FAIL. Tout est simulé : cela valide l'architecture et les tests, pas les
> performances électriques. »

**Avez-vous utilisé un STM32 ?**
> « Pas encore sur du vrai matériel. J'ai travaillé avec ESP32 et Raspberry Pi, avec les
> mêmes périphériques : GPIO, I²C, SPI, UART, ADC. J'ai étudié CubeMX, HAL et DMA, et je
> suis prêt à apprendre vite avec une carte. »

**Avez-vous programmé en Rust ?**
> « Pas en entreprise. J'ai appris Rust pour ce projet et j'ai écrit le démon : serveur
> TCP, gestion des erreurs avec Result, plusieurs clients avec des threads, et 36 tests
> unitaires. »

**Pourquoi ce stage ?**
> « J'aime le travail entre le matériel et le logiciel. Ce stage combine les capteurs MEMS,
> le firmware, Rust et l'interface graphique. C'est exactement ce que je veux apprendre,
> et ce projet montre ma motivation. »
