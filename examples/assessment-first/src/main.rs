use diff_dirs_examples_assessment_first::fixture::{Fixture, scratch};
use diff_dirs_examples_assessment_first::{Result, assess_grouped, assess_legacy, coordinated, drift};

fn main() -> Result<()> {
    let fixture = Fixture::new(&scratch()?)?;
    for (i, target) in fixture.targets.iter().enumerate() {
        let summary = drift(&fixture.source, target, |diff| println!("drift lane {i}: {diff:?}"))?;
        println!("drift lane {i}: {} paired directories", summary.examined_directories);
    }
    let mut legacy = Vec::new();
    assess_legacy(&fixture.source, &fixture.targets, |finish| legacy.push(finish))?;
    let mut grouped = Vec::new();
    let work = assess_grouped(&fixture.source, &fixture.targets, |_, _, _| true, |finish| grouped.push(finish))?;
    assert_eq!(grouped, legacy);
    for finish in grouped {
        println!("finish: {finish:?}");
    }
    println!("grouped donor acquisition: {work:?}");
    let paired = coordinated(&fixture.source, &fixture.targets)?;
    for (relative, lanes) in paired.groups {
        println!("paired: {relative:?} {lanes:?}");
    }
    println!("paired donor acquisition: {:?} root; {:?} total", paired.root_work, paired.total_work);

    #[cfg(feature = "mirror")]
    {
        // A fresh fixture demonstrates that the mirror doesn't depend on the
        // read-only traversals above, even for a one-sided interior.
        let fresh = Fixture::new(&scratch()?)?;
        let mirrored = diff_dirs_examples_assessment_first::mirror::run(&fresh.source, &fresh.targets)?;
        for lane in mirrored.lanes {
            println!("mirror lane {:?}, satisfied={}: {:?}", lane.target, lane.satisfied, lane.totals.completed);
        }
        println!(
            "mirror donor acquisition: {:?} paired; {} opaque listings",
            mirrored.comparison_work, mirrored.opaque_listings
        );
    }
    Ok(())
}
