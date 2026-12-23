import java.io.PrintWriter;
import java.util.*;
import org.matsim.api.core.v01.*;
import org.matsim.api.core.v01.events.*;
import org.matsim.api.core.v01.events.handler.*;
import org.matsim.api.core.v01.network.*;
import org.matsim.api.core.v01.population.*;
import org.matsim.core.config.*;
import org.matsim.core.config.groups.*;
import org.matsim.core.controler.*;
import org.matsim.core.controler.OutputDirectoryHierarchy.OverwriteFileSetting;
import org.matsim.core.population.routes.RouteUtils;
import org.matsim.core.scenario.ScenarioUtils;
import org.matsim.pt.transitSchedule.api.*;
import org.matsim.vehicles.*;

/** Toy runs of MATSim. Usage: CrossCheck chain|bus|grid OUTPUT_DIR [agents] */
public class CrossCheck {
    static Config config(String out, String... types) {
        Config c = ConfigUtils.createConfig();
        c.controller().setOutputDirectory(out);
        c.controller().setOverwriteFileSetting(OverwriteFileSetting.deleteDirectoryIfExists);
        c.controller().setLastIteration(0);
        c.controller().setCreateGraphs(false);
        c.global().setRandomSeed(101);
        c.qsim().setEndTime(30 * 3600);
        // Without these MATSim pushes a blocked vehicle forward after 10 s.
        c.qsim().setStuckTime(1e6);
        c.qsim().setRemoveStuckVehicles(false);
        for (String t : types) {
            var a = new ScoringConfigGroup.ActivityParams(t);
            a.setTypicalDuration(8 * 3600);
            c.scoring().addActivityParams(a);
        }
        var s = new ReplanningConfigGroup.StrategySettings();
        s.setStrategyName("ChangeExpBeta");
        s.setWeight(1);
        c.replanning().addStrategySettings(s);
        return c;
    }

    static Link link(Network n, String id, Node a, Node b, double m, double perHour) {
        Link l = n.getFactory().createLink(Id.createLinkId(id), a, b);
        l.setLength(m);
        l.setFreespeed(10);
        l.setCapacity(perHour);
        l.setNumberOfLanes(1);
        l.setAllowedModes(Set.of("car", "pt"));
        n.addLink(l);
        return l;
    }

    static Node node(Network n, String id, double x, double y) {
        Node a = n.getFactory().createNode(Id.createNodeId(id), new Coord(x, y));
        n.addNode(a);
        return a;
    }

    /** Five links in a row, 600 cars released every 2 s, the fourth link lets out 600 an hour. */
    static void chain(String out) throws Exception {
        Scenario sc = ScenarioUtils.createScenario(config(out, "home", "work"));
        Network n = sc.getNetwork();
        double[] len = {1000, 1000, 500, 500, 1000}, cap = {7200, 3600, 3600, 600, 7200};
        Node prev = node(n, "n0", 0, 0);
        double x = 0;
        List<Id<Link>> ids = new ArrayList<>();
        for (int i = 0; i < 5; i++) {
            x += len[i];
            Node next = node(n, "n" + (i + 1), x, 0);
            ids.add(link(n, "L" + i, prev, next, len[i], cap[i]).getId());
            prev = next;
        }
        // MATSim refuses a network where some node cannot be reached; no car uses this link.
        link(n, "back", prev, n.getNodes().get(Id.createNodeId("n0")), 4000, 3600);
        PopulationFactory f = sc.getPopulation().getFactory();
        for (int k = 0; k < 600; k++) {
            Person p = f.createPerson(Id.createPersonId(k));
            Plan plan = f.createPlan();
            Activity h = f.createActivityFromLinkId("home", ids.get(0));
            h.setEndTime(8 * 3600 + 2 * k);
            plan.addActivity(h);
            Leg leg = f.createLeg("car");
            leg.setRoute(RouteUtils.createNetworkRoute(ids));
            plan.addLeg(leg);
            plan.addActivity(f.createActivityFromLinkId("work", ids.get(4)));
            p.addPlan(plan);
            sc.getPopulation().addPerson(p);
        }
        Controler c = new Controler(sc);
        List<String> rows = new ArrayList<>();
        c.addOverridingModule(new AbstractModule() {
            @Override public void install() {
                addEventHandlerBinding().toInstance((LinkLeaveEventHandler) e ->
                    rows.add(e.getVehicleId() + "," + e.getLinkId() + "," + (int) e.getTime()));
            }
        });
        c.run();
        try (PrintWriter w = new PrintWriter(out + "/leave.csv")) {
            w.println("vehicle,link,time");
            rows.forEach(w::println);
        }
    }

    /** 25 people wait for a bus that carries 10 and comes every 10 minutes. */
    static void bus(String out) {
        Config cfg = config(out, "home", "work");
        cfg.transit().setUseTransit(true);
        Scenario sc = ScenarioUtils.createScenario(cfg);
        Network n = sc.getNetwork();
        Node a = node(n, "a", 0, 0), b = node(n, "b", 1000, 0), d = node(n, "d", 6000, 0);
        Link l0 = link(n, "L0", a, b, 1000, 3600), l1 = link(n, "L1", b, d, 5000, 3600);
        link(n, "back", d, a, 6000, 3600);
        TransitSchedule ts = sc.getTransitSchedule();
        TransitScheduleFactory tf = ts.getFactory();
        TransitStopFacility s0 = tf.createTransitStopFacility(Id.create("s0", TransitStopFacility.class), b.getCoord(), false);
        TransitStopFacility s1 = tf.createTransitStopFacility(Id.create("s1", TransitStopFacility.class), d.getCoord(), false);
        s0.setLinkId(l0.getId());
        s1.setLinkId(l1.getId());
        ts.addStopFacility(s0);
        ts.addStopFacility(s1);
        TransitRoute r = tf.createTransitRoute(Id.create("r", TransitRoute.class),
            RouteUtils.createNetworkRoute(List.of(l0.getId(), l1.getId())),
            List.of(tf.createTransitRouteStop(s0, 0, 60), tf.createTransitRouteStop(s1, 600, 660)), "pt");
        Vehicles vs = sc.getTransitVehicles();
        VehicleType vt = vs.getFactory().createVehicleType(Id.create("bus", VehicleType.class));
        vt.setNetworkMode("pt");
        vt.getCapacity().setSeats(10);
        vt.getCapacity().setStandingRoom(0);
        vs.addVehicleType(vt);
        for (int i = 0; i < 4; i++) {
            Id<Vehicle> id = Id.createVehicleId("bus" + i);
            vs.addVehicle(vs.getFactory().createVehicle(id, vt));
            Departure dep = tf.createDeparture(Id.create(i, Departure.class), 8 * 3600 + 600 * i);
            dep.setVehicleId(id);
            r.addDeparture(dep);
        }
        TransitLine line = tf.createTransitLine(Id.create("line", TransitLine.class));
        line.addRoute(r);
        ts.addTransitLine(line);
        PopulationFactory f = sc.getPopulation().getFactory();
        for (int k = 0; k < 25; k++) {
            Person p = f.createPerson(Id.createPersonId(k));
            Plan plan = f.createPlan();
            Activity h = f.createActivityFromCoord("home", b.getCoord());
            h.setLinkId(l0.getId());
            h.setEndTime(7 * 3600 + 3000 + k);
            plan.addActivity(h);
            plan.addLeg(f.createLeg("pt"));
            Activity w = f.createActivityFromCoord("work", d.getCoord());
            w.setLinkId(l1.getId());
            plan.addActivity(w);
            p.addPlan(plan);
            sc.getPopulation().addPerson(p);
        }
        Controler c = new Controler(sc);
        Map<String, Integer> boarded = new TreeMap<>();
        c.addOverridingModule(new AbstractModule() {
            @Override public void install() {
                addEventHandlerBinding().toInstance((PersonEntersVehicleEventHandler) e -> {
                    if (!e.getPersonId().toString().startsWith("pt_")) boarded.merge(e.getVehicleId().toString(), 1, Integer::sum);
                });
            }
        });
        c.run();
        System.out.println("RESULT boarded " + boarded);
    }

    /** Random home-work-home car trips on a 60 by 60 grid, for timing only. */
    static void grid(String out, int agents) {
        Config cfg = config(out, "home", "work");
        int cores = Runtime.getRuntime().availableProcessors();
        cfg.global().setNumberOfThreads(cores);
        cfg.qsim().setNumberOfThreads(cores);
        cfg.qsim().setStuckTime(10);
        cfg.qsim().setFlowCapFactor(1);
        cfg.controller().setLastIteration(2);
        cfg.controller().setWriteEventsInterval(0);
        cfg.controller().setWritePlansInterval(0);
        var s = new ReplanningConfigGroup.StrategySettings();
        s.setStrategyName("ReRoute");
        s.setWeight(0.1);
        cfg.replanning().addStrategySettings(s);
        Scenario sc = ScenarioUtils.createScenario(cfg);
        Network n = sc.getNetwork();
        int g = 60;
        Node[][] v = new Node[g][g];
        for (int i = 0; i < g; i++) for (int j = 0; j < g; j++) v[i][j] = node(n, i + "_" + j, i * 300, j * 300);
        for (int i = 0; i < g; i++) for (int j = 0; j < g; j++) {
            if (i + 1 < g) { link(n, "e" + i + "_" + j, v[i][j], v[i + 1][j], 300, 1800); link(n, "w" + i + "_" + j, v[i + 1][j], v[i][j], 300, 1800); }
            if (j + 1 < g) { link(n, "n" + i + "_" + j, v[i][j], v[i][j + 1], 300, 1800); link(n, "s" + i + "_" + j, v[i][j + 1], v[i][j], 300, 1800); }
        }
        List<Id<Link>> all = new ArrayList<>(n.getLinks().keySet());
        Random rnd = new Random(101);
        PopulationFactory f = sc.getPopulation().getFactory();
        for (int k = 0; k < agents; k++) {
            Person p = f.createPerson(Id.createPersonId(k));
            Plan plan = f.createPlan();
            Id<Link> home = all.get(rnd.nextInt(all.size())), work = all.get(rnd.nextInt(all.size()));
            Activity h = f.createActivityFromLinkId("home", home);
            h.setEndTime(6 * 3600 + rnd.nextInt(4 * 3600));
            Activity w = f.createActivityFromLinkId("work", work);
            w.setEndTime(16 * 3600 + rnd.nextInt(4 * 3600));
            plan.addActivity(h);
            plan.addLeg(f.createLeg("car"));
            plan.addActivity(w);
            plan.addLeg(f.createLeg("car"));
            plan.addActivity(f.createActivityFromLinkId("home", home));
            p.addPlan(plan);
            sc.getPopulation().addPerson(p);
        }
        System.out.println("RESULT links " + all.size() + " agents " + agents);
        new Controler(sc).run();
    }

    public static void main(String[] a) throws Exception {
        switch (a[0]) {
            case "chain" -> chain(a[1]);
            case "bus" -> bus(a[1]);
            case "grid" -> grid(a[1], Integer.parseInt(a[2]));
            default -> throw new IllegalArgumentException(a[0]);
        }
    }
}
